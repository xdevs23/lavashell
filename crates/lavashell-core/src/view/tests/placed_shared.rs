// SPDX-License-Identifier: GPL-3.0-only
use super::boundary_comparison::{Boundary, grower, holder, linear};
use super::material_motion::painted_fills;
use super::*;
use crate::animation::Animation;
use crate::color::samples::BLUE;
use crate::geometry::{Axis, Color};
use crate::scroll::ScrollState;
use crate::units::Finite;
use lavashell_enum_values::enum_with_values;
use std::time::Duration;

const TALL_WINDOW: Size = Size::new(Dp::new(500.0), Dp::new(900.0));

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    enum Change {
        Scroll,
        Grow,
        GrowWithViewport,
        GrowScaled,
        GrowWhileSliding,
        ScrollNested,
    }

    const ALL;
}

#[derive(Clone)]
struct Controls {
    scroll: ScrollState,
    grown: State<Dp>,
    activations: State<u32>,
}

impl Controls {
    fn new() -> Self {
        Self {
            scroll: ScrollState::new(Axis::Vertical),
            grown: State::new(30.dp()),
            activations: State::new(0),
        }
    }
}

fn shared_card(ui: &mut Ui, activations: &State<u32>) {
    let activations = activations.clone();
    let modifier = Modifier::new()
        .background(Color::WHITE)
        .transition(linear(1000))
        .tag("shared")
        .on_activate(move |_| activations.update(|count| *count += 1));
    ui.shared("shared", modifier, |ui| {
        ui.spacer(60.dp(), 40.dp(), Modifier::new());
    });
}

fn grower_and_holder(ui: &mut Ui, boundary: Boundary, controls: &Controls) {
    grower(ui, &controls.grown);
    let activations = controls.activations.clone();
    holder(ui, boundary, move |ui| {
        shared_card(ui, &activations);
    });
}

fn scrolled_holder(ui: &mut Ui, boundary: Boundary, controls: &Controls, nested: bool) {
    let activations = controls.activations.clone();
    ui.scroll(
        controls.scroll.clone(),
        Modifier::new().size(200.dp(), 250.dp()),
        move |ui| {
            ui.spacer(100.dp(), 100.dp(), Modifier::new());
            let activations = activations.clone();
            if nested {
                holder(ui, boundary, move |ui| {
                    ui.spacer(10.dp(), 20.dp(), Modifier::new());
                    let activations = activations.clone();
                    holder(ui, boundary, move |ui| {
                        shared_card(ui, &activations);
                    });
                });
            } else {
                holder(ui, boundary, move |ui| {
                    shared_card(ui, &activations);
                });
            }
            ui.spacer(100.dp(), 400.dp(), Modifier::new());
        },
    );
}

fn view_for(change: Change, boundary: Boundary, controls: &Controls) -> View {
    let controls = controls.clone();
    View::new(crate::platform::fixture::facts(), move |ui| match change {
        Change::Scroll => scrolled_holder(ui, boundary, &controls, false),
        Change::ScrollNested => scrolled_holder(ui, boundary, &controls, true),
        Change::Grow | Change::GrowWithViewport => {
            let controls = controls.clone();
            ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                grower_and_holder(ui, boundary, &controls);
            });
        }
        Change::GrowScaled => {
            let controls = controls.clone();
            let scaled = Modifier::new()
                .visual_scale(crate::constant!(Positive::try_new(0.5)))
                .size(300.dp(), 600.dp());
            ui.layout(Axis::Vertical, scaled, move |ui| {
                grower_and_holder(ui, boundary, &controls);
            });
        }
        Change::GrowWhileSliding => {
            let controls = controls.clone();
            let slide = Presence::default().slide(crate::constant!(slide_offset(0.0, 80.0)));
            let transition = Transition::new(linear(2000)).enter(slide);
            ui.scoped(
                "sliding",
                Modifier::new().transition(transition),
                move |ui| {
                    grower_and_holder(ui, boundary, &controls);
                },
            );
        }
    })
}

#[derive(Debug, PartialEq)]
struct Observed {
    shown: Vec<Vec<Rect>>,
    bounds: Rect,
    activations: u32,
}

struct Run {
    view: View,
    scene: Scene,
    controls: Controls,
    change: Change,
}

impl Run {
    fn new(change: Change, boundary: Boundary) -> Result<Self, TestError> {
        let controls = Controls::new();
        let mut run = Self {
            view: view_for(change, boundary, &controls),
            scene: Scene::default(),
            controls,
            change,
        };
        if let Change::GrowWithViewport = change {
            run.view.set_viewport_origin(Point::new(0.dp(), 300.dp()));
        }
        show_frame(&mut run.scene, &mut run.view, TALL_WINDOW, 0)?;
        Ok(run)
    }

    fn apply(&mut self, at: u64) -> TestResult {
        match self.change {
            Change::Scroll | Change::ScrollNested => self.controls.scroll.jump_to(50.dp()),
            Change::Grow | Change::GrowScaled | Change::GrowWhileSliding => {
                self.controls.grown.set(130.dp());
            }
            Change::GrowWithViewport => {
                self.controls.grown.set(330.dp());
                self.view.set_viewport_origin(Point::default());
            }
        }
        show_frame(&mut self.scene, &mut self.view, TALL_WINDOW, at)
    }

    fn shown_at(&mut self, ms: u64) -> Result<Vec<Rect>, TestError> {
        let fills = painted_fills(&self.scene.at(ms).commands())?;
        Ok(fills.into_iter().map(|fill| fill.rect).collect())
    }

    fn observe(mut self, from: u64) -> Result<Observed, TestError> {
        let mut shown = Vec::new();
        for ms in [0, 250, 500, 750] {
            shown.push(self.shown_at(from + ms)?);
        }
        let halfway = (shown[2].first().copied()).required("the shared node shown halfway")?;
        self.view
            .record_presentation(Duration::from_millis(from + 500));
        let below = Point::new(halfway.x + 5.dp(), halfway.y + halfway.height + 5.dp());
        press_and_release_at(&mut self.view, below);
        press_and_release_at(&mut self.view, halfway.center());
        show_frame(&mut self.scene, &mut self.view, TALL_WINDOW, from + 1000)?;
        shown.push(self.shown_at(from + 1000)?);
        Ok(Observed {
            shown,
            bounds: self.view.tagged_bounds(&"shared")?,
            activations: self.controls.activations.get(),
        })
    }
}

fn observed(change: Change, boundary: Boundary, at: u64) -> Result<Observed, TestError> {
    let mut run = Run::new(change, boundary)?;
    if at > 0 {
        show_frame(&mut run.scene, &mut run.view, TALL_WINDOW, at)?;
    }
    run.apply(at)?;
    run.observe(at)
}

#[test]
fn a_shared_node_in_a_reused_component_shows_and_takes_presses_like_one_outside_components()
-> TestResult {
    for change in Change::ALL {
        for at in [0, 500] {
            let component = observed(change, Boundary::Component, at)?;
            let plain = observed(change, Boundary::Plain, at)?;
            assert_eq!(component, plain, "{change:?} at {at}");
            assert_eq!(component.activations, 1, "{change:?} at {at}");
        }
    }
    Ok(())
}

#[test]
fn a_shared_node_follows_its_new_place_on_the_screen_after_an_ancestor_moves() -> TestResult {
    for change in [Change::Scroll, Change::Grow, Change::ScrollNested] {
        let mut run = Run::new(change, Boundary::Component)?;
        let start = run.shown_at(0)?;
        run.apply(0)?;
        assert_eq!(run.shown_at(0)?, start, "{change:?}");
        let end = run.observe(0)?.shown[4].clone();
        assert_ne!(end, start, "{change:?}");
    }
    let mut run = Run::new(Change::GrowWithViewport, Boundary::Component)?;
    let start = run.shown_at(0)?;
    run.apply(0)?;
    let shown = run.observe(0)?.shown;
    let laid_out = [start[0].translated(Point::new(Dp::ZERO, 300.dp()))];
    assert!(shown.iter().all(|frame| *frame == laid_out));
    Ok(())
}

#[test]
fn a_component_holding_a_shared_node_is_reused_when_an_ancestor_moves() -> TestResult {
    for (change, repainted) in [
        (Change::Scroll, 0),
        (Change::Grow, 1),
        (Change::GrowWithViewport, 1),
        (Change::GrowScaled, 1),
        (Change::GrowWhileSliding, 2),
        (Change::ScrollNested, 0),
    ] {
        let mut run = Run::new(change, Boundary::Component)?;
        let before = run.view.stats();
        run.apply(0)?;
        let after = run.view.stats();
        let painted = after.painted_components - before.painted_components;
        assert_eq!(painted, repainted, "{change:?}");
        assert!(
            after.reused_components > before.reused_components,
            "{change:?}"
        );
    }
    Ok(())
}

fn crossing_page(boundary: Boundary, scroll: &ScrollState) -> impl Fn(&mut Ui) + 'static {
    let scroll = scroll.clone();
    move |ui| {
        ui.scroll(
            scroll.clone(),
            Modifier::new().size(200.dp(), 250.dp()),
            move |ui| {
                ui.spacer(100.dp(), 100.dp(), Modifier::new());
                holder(ui, boundary, |ui| {
                    let modifier = Modifier::new().background(Color::WHITE).tag("from");
                    ui.shared("title", modifier, |ui| {
                        ui.spacer(60.dp(), 40.dp(), Modifier::new());
                    });
                });
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    }
}

fn crossing_list(ui: &mut Ui) {
    let modifier = Modifier::new()
        .offset(300.dp(), 20.dp())
        .background(BLUE)
        .tag("to");
    ui.shared("title", modifier, |ui| {
        ui.spacer(120.dp(), 20.dp(), Modifier::new());
    });
}

struct Flown {
    shown: Vec<Rect>,
    painted: u64,
    reused: u64,
}

fn flown_after_scrolling(boundary: Boundary) -> Result<Flown, TestError> {
    let progress = Animation::new(Finite::ZERO)?;
    let scroll = ScrollState::new(Axis::Vertical);
    let (crossing, page) = (progress.clone(), crossing_page(boundary, &scroll));
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let from = ui.view("page", Modifier::new(), &page);
        let to = ui.view("list", Modifier::new(), crossing_list);
        ui.crossing(from, to, &crossing);
    });
    let mut scene = Scene::default();
    progress.snap(Finite::try_new(0.25)?)?;
    show_frame(&mut scene, &mut view, TALL_WINDOW, 0)?;
    let before = view.stats();
    scroll.jump_to(40.dp());
    progress.snap(Finite::try_new(0.5)?)?;
    show_frame(&mut scene, &mut view, TALL_WINDOW, 0)?;
    let after = view.stats();
    let fills = painted_fills(&scene.commands())?;
    Ok(Flown {
        shown: fills.into_iter().map(|fill| fill.rect).collect(),
        painted: after.painted_components - before.painted_components,
        reused: after.reused_components - before.reused_components,
    })
}

#[test]
fn a_flight_from_a_reused_component_starts_where_the_scrolled_node_is_laid_out() -> TestResult {
    let component = flown_after_scrolling(Boundary::Component)?;
    let plain = flown_after_scrolling(Boundary::Plain)?;
    assert_eq!(component.shown, plain.shown);
    let halfway_from_scrolled = Rect::new(150.dp(), 40.dp(), 90.dp(), 30.dp());
    assert_eq!(component.shown, [halfway_from_scrolled]);
    assert_eq!((component.painted, component.reused), (0, 1));
    Ok(())
}
