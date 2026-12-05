// SPDX-License-Identifier: GPL-3.0-only
use super::boundary_comparison::{Boundary, grower, held_in, holder, linear};
use super::material_motion::painted_fills;
use super::shared_motion::{MOMENTS, at};
use super::*;
use crate::animation::Animation;
use crate::color::samples::{BLUE, VIOLET};
use crate::geometry::{Axis, Color};
use crate::units::Finite;

fn shown_fills(scene: &Scene) -> Result<Vec<(Rect, Color)>, TestError> {
    let fills = painted_fills(&scene.commands())?;
    Ok(fills
        .into_iter()
        .map(|fill| (fill.rect, fill.color))
        .collect())
}

fn accessible_bounds(view: &View, tag: &'static str) -> Result<Rect, TestError> {
    let node = (view.nodes.iter())
        .find(|node| node.has_tag(&tag))
        .required("a tagged node")?;
    let accessible = (view.accessibility().nodes.get(&node.id)).required("an accessible node")?;
    Ok(accessible.bounds)
}

fn nested_cards(ui: &mut Ui) {
    let outer = Modifier::new()
        .background(BLUE)
        .padding(10.dp())
        .transition(linear(1000));
    ui.shared("outer", outer, |ui| {
        let inner = Modifier::new()
            .background(VIOLET)
            .padding(10.dp())
            .transition(linear(500));
        ui.shared("inner", inner, |ui| {
            let leaf = Modifier::new().tag("leaf").on_activate(|_| {});
            ui.spacer(40.dp(), 20.dp(), leaf);
        });
    });
}

#[derive(Debug, PartialEq)]
struct Seen {
    fills: Vec<(Rect, Color)>,
    leaf: Rect,
    accessible: Rect,
}

struct NestedFlight {
    seen: Vec<Seen>,
    reused: u64,
}

fn seen_while_nested_cards_fly(boundary: Boundary) -> Result<NestedFlight, TestError> {
    let grown = State::new(30.dp());
    let height = grown.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let height = height.clone();
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            grower(ui, &height);
            holder(ui, boundary, nested_cards);
        });
    });
    let mut scene = Scene::default();
    at(&mut scene, &mut view, 0)?;
    let reused = view.stats().reused_components;
    grown.set(130.dp());
    let mut seen = Vec::new();
    for ms in MOMENTS {
        at(&mut scene, &mut view, ms)?;
        seen.push(Seen {
            fills: shown_fills(&scene)?,
            leaf: view.tagged_bounds(&"leaf")?,
            accessible: accessible_bounds(&view, "leaf")?,
        });
    }
    Ok(NestedFlight {
        seen,
        reused: view.stats().reused_components - reused,
    })
}

#[test]
fn a_shared_node_flying_inside_another_in_a_reused_component_places_its_content_like_outside()
-> TestResult {
    let component = seen_while_nested_cards_fly(Boundary::Component)?;
    let plain = seen_while_nested_cards_fly(Boundary::Plain)?;
    assert_eq!(component.seen, plain.seen);
    assert!(component.reused > 0);
    let (halfway, start) = (&component.seen[2], &component.seen[0]);
    assert_ne!(halfway.leaf, start.leaf);
    let gap = |seen: &Seen| seen.fills[1].0.y - seen.fills[0].0.y;
    assert_ne!(gap(halfway), gap(start));
    Ok(())
}

fn arriving(ui: &mut Ui) {
    let entering = Presence::default().slide(crate::constant!(slide_offset(60.0, 0.0)));
    let arrival = Transition::new(linear(1000))
        .instant_at_rest()
        .enter(entering);
    let modifier = Modifier::new().background(VIOLET).transition(arrival);
    ui.key("arriving", modifier, |ui| {
        ui.spacer(30.dp(), 20.dp(), Modifier::new());
    });
}

fn card_with_an_arrival(ui: &mut Ui) {
    let card = Modifier::new().background(BLUE).transition(linear(1000));
    ui.shared("card", card, arriving);
}

fn sliding_root() -> Modifier {
    let entering = Presence::default().slide(crate::constant!(slide_offset(0.0, 80.0)));
    Modifier::new().transition(Transition::new(linear(1000)).enter(entering))
}

struct Sampled {
    fills: Vec<Vec<(Rect, Color)>>,
    reused: u64,
}

fn sampled_while_the_root_slides(view: &mut View, other: &State<Dp>) -> Result<Sampled, TestError> {
    let mut scene = Scene::default();
    at(&mut scene, view, 0)?;
    let reused = view.stats().reused_components;
    let mut fills = Vec::new();
    for (ms, height) in [(250, 20.dp()), (500, 30.dp()), (750, 40.dp())] {
        other.set(height);
        at(&mut scene, view, ms)?;
        fills.push(shown_fills(&scene)?);
    }
    Ok(Sampled {
        fills,
        reused: view.stats().reused_components - reused,
    })
}

fn arrival_in_a_sliding_root(boundary: Boundary) -> Result<Sampled, TestError> {
    let other = State::new(10.dp());
    let height = other.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let height = height.clone();
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            held_in(ui, boundary, sliding_root(), card_with_an_arrival);
            grower(ui, &height);
        });
    });
    sampled_while_the_root_slides(&mut view, &other)
}

#[test]
fn an_arrival_painted_above_a_shared_node_of_a_sliding_reused_component_rests_like_outside()
-> TestResult {
    let component = arrival_in_a_sliding_root(Boundary::Component)?;
    let plain = arrival_in_a_sliding_root(Boundary::Plain)?;
    assert_eq!(component.fills, plain.fills);
    assert_eq!(component.reused, 3);
    assert_eq!(component.fills[0].len(), 2);
    Ok(())
}

fn flight_into_a_sliding_root(boundary: Boundary) -> Result<Sampled, TestError> {
    let progress = Animation::new(Finite::ZERO)?;
    progress.snap(Finite::try_new(0.5)?)?;
    let other = State::new(10.dp());
    let (crossing, height) = (progress.clone(), other.clone());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let from = ui.view("page", Modifier::new(), |ui| {
            let title = Modifier::new().background(Color::WHITE);
            ui.shared("title", title, |ui| {
                ui.spacer(60.dp(), 40.dp(), Modifier::new());
            });
        });
        let height = height.clone();
        let to = ui.view("list", Modifier::new(), move |ui| {
            let height = height.clone();
            ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                held_in(ui, boundary, sliding_root(), |ui| {
                    let card = Modifier::new().background(BLUE).transition(linear(1000));
                    ui.shared("card", card, |ui| {
                        let title = Modifier::new().offset(200.dp(), 20.dp()).background(VIOLET);
                        ui.shared("title", title, |ui| {
                            ui.spacer(120.dp(), 20.dp(), Modifier::new());
                        });
                    });
                });
                grower(ui, &height);
            });
        });
        ui.crossing(from, to, &crossing);
    });
    sampled_while_the_root_slides(&mut view, &other)
}

#[test]
fn a_flight_into_a_shared_node_of_a_sliding_reused_component_lands_like_outside() -> TestResult {
    let component = flight_into_a_sliding_root(Boundary::Component)?;
    let plain = flight_into_a_sliding_root(Boundary::Plain)?;
    assert_eq!(component.fills, plain.fills);
    assert_eq!(component.reused, 3);
    Ok(())
}

fn blurred_card(ui: &mut Ui) {
    let scaled = Modifier::new().visual_scale(crate::constant!(Positive::try_new(0.9)));
    ui.layout(Axis::Vertical, scaled, |ui| {
        ui.layout(Axis::Vertical, Modifier::new().blur(2.dp()), |ui| {
            let card = Modifier::new().background(BLUE).transition(linear(1000));
            ui.shared("card", card, |ui| {
                ui.spacer(70.dp(), 30.dp(), Modifier::new());
            });
        });
    });
}

#[test]
fn a_still_component_flattening_a_shared_node_under_an_uneven_scale_stays_reused() -> TestResult {
    let other = State::new(10.dp());
    let height = other.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let height = height.clone();
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            ui.spacer(13.dp(), Dp::new(37.3), Modifier::new());
            let scaled = Modifier::new().visual_scale(crate::constant!(Positive::try_new(0.95)));
            ui.layout(Axis::Vertical, scaled, move |ui| {
                holder(ui, Boundary::Component, blurred_card);
            });
            grower(ui, &height);
        });
    });
    let mut scene = Scene::default();
    at(&mut scene, &mut view, 0)?;
    let before = view.stats();
    for (ms, height) in [(100, 20.dp()), (200, 30.dp())] {
        other.set(height);
        at(&mut scene, &mut view, ms)?;
    }
    let after = view.stats();
    assert_eq!(after.painted_components, before.painted_components + 2);
    assert_eq!(after.reused_components, before.reused_components + 2);
    assert!(!view.needs_visual_frame());
    Ok(())
}
