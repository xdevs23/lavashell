// SPDX-License-Identifier: GPL-3.0-only
use super::boundary_comparison::{Boundary, grower, held_in, linear};
use super::material_motion::painted_fills;
use super::*;
use crate::geometry::{Axis, Color};
use crate::scene::DrawCommand;
use crate::scroll::ScrollState;
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy)]
    enum Around {
        Parent,
        Scaled,
        Scrolled,
        SlidingComponent,
    }

    const ALL;
}

fn card(ui: &mut Ui, boundary: Boundary, activations: &State<u32>) {
    let activations = activations.clone();
    let modifier = Modifier::new()
        .background(Color::WHITE)
        .transition(linear(1000))
        .tag("card")
        .on_activate(move |_| activations.update(|count| *count += 1));
    held_in(ui, boundary, modifier, |ui| {
        ui.spacer(60.dp(), 40.dp(), Modifier::new());
    });
}

fn grower_and_card(ui: &mut Ui, boundary: Boundary, grown: &State<Dp>, activations: &State<u32>) {
    grower(ui, grown);
    card(ui, boundary, activations);
}

struct Scenario {
    view: View,
    scene: Scene,
    grown: State<Dp>,
    activations: State<u32>,
    scroll: ScrollState,
}

fn scenario(around: Around, boundary: Boundary) -> Scenario {
    let grown = State::new(30.dp());
    let activations = State::new(0);
    let (height, activated) = (grown.clone(), activations.clone());
    let scroll = ScrollState::new(Axis::Vertical);
    scroll.jump_to(20.dp());
    let list = scroll.clone();
    let view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (height, activated) = (height.clone(), activated.clone());
        let content = move |ui: &mut Ui| grower_and_card(ui, boundary, &height, &activated);
        match around {
            Around::Parent => ui.layout(Axis::Vertical, Modifier::new(), content),
            Around::Scaled => ui.layout(
                Axis::Vertical,
                Modifier::new()
                    .visual_scale(crate::constant!(Positive::try_new(0.5)))
                    .size(200.dp(), 300.dp()),
                content,
            ),
            Around::Scrolled => ui.scroll(
                list.clone(),
                Modifier::new().size(200.dp(), 250.dp()),
                |ui| {
                    content(ui);
                    ui.spacer(10.dp(), 400.dp(), Modifier::new());
                },
            ),
            Around::SlidingComponent => {
                let slide = Presence::default().slide(crate::constant!(slide_offset(0.0, 50.0)));
                let transition = Transition::new(linear(2000)).enter(slide);
                ui.scoped("outer", Modifier::new().transition(transition), content);
            }
        }
    });
    Scenario {
        view,
        scene: Scene::default(),
        grown,
        activations,
        scroll,
    }
}

fn card_shown(scene: &Scene) -> Result<Rect, TestError> {
    let fills = painted_fills(&scene.commands())?;
    assert_eq!(fills.len(), 1);
    Ok(fills[0].rect)
}

fn shown_while_the_card_moves(around: Around, boundary: Boundary) -> Result<Vec<Rect>, TestError> {
    let mut run = scenario(around, boundary);
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    run.grown.set(130.dp());
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    let mut shown = Vec::new();
    for ms in [0, 250, 500, 750] {
        shown.push(card_shown(run.scene.at(ms))?);
    }
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 1000)?;
    shown.push(card_shown(&run.scene)?);
    shown.push(run.view.tagged_bounds(&"card")?);
    Ok(shown)
}

#[test]
fn a_component_root_with_a_transition_moves_like_the_same_node_outside_a_component() -> TestResult {
    for around in Around::ALL {
        let component = shown_while_the_card_moves(around, Boundary::Component)?;
        let plain = shown_while_the_card_moves(around, Boundary::Plain)?;
        assert_eq!(component, plain);
        assert_ne!(component[0], component[4]);
    }
    Ok(())
}

#[test]
fn a_component_root_moved_inside_its_parent_reuses_its_painting() -> TestResult {
    for around in [Around::Parent, Around::Scaled, Around::Scrolled] {
        let mut run = scenario(around, Boundary::Component);
        show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
        let before = run.view.stats();
        run.grown.set(130.dp());
        show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
        let after = run.view.stats();
        assert_eq!(after.painted_components, before.painted_components + 1);
        assert_eq!(after.reused_components, before.reused_components + 1);
    }
    Ok(())
}

#[test]
fn a_press_on_a_reused_component_root_lands_where_its_move_shows_it() -> TestResult {
    let mut run = scenario(Around::Parent, Boundary::Component);
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    run.grown.set(130.dp());
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    let halfway = card_shown(run.scene.at(500))?;
    run.view.record_presentation(Duration::from_millis(500));
    let below = Point::new(halfway.x + 10.dp(), halfway.y + halfway.height + 10.dp());
    press_and_release_at(&mut run.view, below);
    assert_eq!(run.activations.get(), 0);
    let inside = Point::new(halfway.x + 10.dp(), halfway.y + 10.dp());
    press_and_release_at(&mut run.view, inside);
    assert_eq!(run.activations.get(), 1);
    Ok(())
}

#[test]
fn a_component_root_stays_still_and_reused_while_its_parent_scrolls() -> TestResult {
    let mut run = scenario(Around::Scrolled, Boundary::Component);
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    let start = card_shown(&run.scene)?;
    let before = run.view.stats();
    run.scroll.jump_to(60.dp());
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    assert_eq!(
        run.view.stats().painted_components,
        before.painted_components
    );
    assert!(run.view.stats().reused_components > before.reused_components);
    let scrolled = card_shown(&run.scene)?;
    assert_eq!(scrolled.y, start.y - 40.dp());
    assert_eq!(card_shown(run.scene.at(500))?, scrolled);
    Ok(())
}

fn shown_while_moved_again_halfway(
    around: Around,
    boundary: Boundary,
) -> Result<Vec<Rect>, TestError> {
    let mut run = scenario(around, boundary);
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    run.grown.set(130.dp());
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 0)?;
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 500)?;
    run.grown.set(60.dp());
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 500)?;
    let mut shown = Vec::new();
    for ms in [500, 750, 1000, 1250] {
        shown.push(card_shown(run.scene.at(ms))?);
    }
    show_frame(&mut run.scene, &mut run.view, WINDOW_SIZE, 1500)?;
    shown.push(card_shown(&run.scene)?);
    shown.push(run.view.tagged_bounds(&"card")?);
    Ok(shown)
}

#[test]
fn a_component_root_moved_again_halfway_through_its_move_turns_like_outside() -> TestResult {
    for around in Around::ALL {
        let component = shown_while_moved_again_halfway(around, Boundary::Component)?;
        let plain = shown_while_moved_again_halfway(around, Boundary::Plain)?;
        assert_eq!(component, plain);
        assert_ne!(component[0], component[4]);
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Leaving {
    fills: Vec<Rect>,
    opacities: Vec<f64>,
}

fn opacities(scene: &Scene) -> Vec<f64> {
    (scene.commands().iter())
        .filter_map(|command| match command {
            DrawCommand::Opacity(opacity) => Some(*opacity),
            _ => None,
        })
        .collect()
}

fn shown_while_the_card_leaves(boundary: Boundary) -> Result<Vec<Leaving>, TestError> {
    let visible = State::new(true);
    let kept = visible.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let kept = kept.clone();
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            ui.spacer(10.dp(), 30.dp(), Modifier::new());
            if kept.get() {
                let transition = Transition::new(linear(1000)).exit(Presence::fade());
                let modifier = Modifier::new()
                    .background(Color::WHITE)
                    .transition(transition);
                held_in(ui, boundary, modifier, |ui| {
                    ui.spacer(60.dp(), 40.dp(), Modifier::new());
                });
            }
        });
    });
    let mut scene = Scene::default();
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    visible.set(false);
    let mut leaving = Vec::new();
    for ms in [0, 250, 500, 750] {
        show_frame(&mut scene, &mut view, WINDOW_SIZE, ms)?;
        let at = scene.at(ms);
        let fills = painted_fills(&at.commands())?;
        leaving.push(Leaving {
            fills: fills.into_iter().map(|fill| fill.rect).collect(),
            opacities: opacities(at),
        });
    }
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 1000)?;
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 1000)?;
    leaving.push(Leaving {
        fills: painted_fills(&scene.commands())?
            .into_iter()
            .map(|fill| fill.rect)
            .collect(),
        opacities: opacities(&scene),
    });
    Ok(leaving)
}

#[test]
fn a_leaving_component_root_fades_out_where_the_same_node_outside_a_component_fades() -> TestResult
{
    let component = shown_while_the_card_leaves(Boundary::Component)?;
    let plain = shown_while_the_card_leaves(Boundary::Plain)?;
    assert_eq!(component, plain);
    assert_eq!(component[2].opacities, [0.5]);
    assert_eq!(component[2].fills.len(), 1);
    assert_eq!(component[4].fills, []);
    Ok(())
}

fn sliding_root_with_an_arrival(ui: &mut Ui, boundary: Boundary) {
    let sliding = Presence::default().slide(crate::constant!(slide_offset(0.0, 80.0)));
    let root = Modifier::new().transition(Transition::new(linear(1000)).enter(sliding));
    held_in(ui, boundary, root, |ui| {
        let entering = Presence::default().slide(crate::constant!(slide_offset(60.0, 0.0)));
        let arrival = Transition::new(linear(1000))
            .instant_at_rest()
            .enter(entering);
        let modifier = Modifier::new().background(Color::WHITE).transition(arrival);
        ui.key("arriving", modifier, |ui| {
            ui.spacer(30.dp(), 20.dp(), Modifier::new());
        });
    });
}

struct Arrival {
    shown: Vec<Rect>,
    reused: u64,
}

fn arrival_shown_while_its_root_slides(boundary: Boundary) -> Result<Arrival, TestError> {
    let other = State::new(10.dp());
    let height = other.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let height = height.clone();
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            sliding_root_with_an_arrival(ui, boundary);
            let height = height.clone();
            ui.scoped("other", Modifier::new(), move |ui| {
                ui.spacer(10.dp(), height.get(), Modifier::new());
            });
        });
    });
    let mut scene = Scene::default();
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let reused = view.stats().reused_components;
    let mut shown = Vec::new();
    for (ms, height) in [(250, 20.dp()), (500, 30.dp()), (750, 40.dp())] {
        other.set(height);
        show_frame(&mut scene, &mut view, WINDOW_SIZE, ms)?;
        shown.push(card_shown(&scene)?);
    }
    Ok(Arrival {
        shown,
        reused: view.stats().reused_components - reused,
    })
}

#[test]
fn an_arrival_painted_above_a_sliding_reused_component_root_rests_like_outside() -> TestResult {
    let component = arrival_shown_while_its_root_slides(Boundary::Component)?;
    let plain = arrival_shown_while_its_root_slides(Boundary::Plain)?;
    assert_eq!(component.shown, plain.shown);
    assert_eq!(component.reused, 3);
    Ok(())
}
