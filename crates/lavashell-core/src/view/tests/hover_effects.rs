// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Easing, MotionSpec, Tween};
use crate::brush::Brush;
use crate::effects::{HoverEffect, HoverEffectInput};
use crate::geometry::{Axis, Color};
use crate::gradient::{ColorStop, Gradient, GradientKind};
use crate::scene::Drawing;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const CARD: Size = Size::new(Dp::new(200.0), Dp::new(100.0));
const ABOVE_CARD: Dp = Dp::new(30.0);
const OUTSIDE: Point = Point::new(Dp::new(400.0), Dp::new(280.0));

fn at(x: f64, y: f64) -> Point {
    Point::new(x.dp(), y.dp())
}

struct Spotlight {
    radius: Dp,
    motion: MotionSpec,
}

impl Spotlight {
    fn instant(radius: Dp) -> Self {
        Self {
            radius,
            motion: MotionSpec::Instant,
        }
    }
}

impl HoverEffect for Spotlight {
    fn paint(&self, drawing: &mut Drawing<'_>, shape: &Shape, hover: HoverEffectInput) {
        let kind = GradientKind::Radial {
            center: hover.pointer,
            radius: self.radius,
        };
        let glow = Color::WHITE.with_alpha(hover.presence.get());
        let stops = [
            ColorStop::new(0.0, glow),
            ColorStop::new(1.0, Color::TRANSPARENT),
        ];
        let light = Gradient::new(kind, stops);
        drawing.fill(shape.clone(), light);
    }

    fn presence_motion(&self) -> MotionSpec {
        self.motion
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    center: Point,
    radius: Dp,
    alpha: f64,
}

fn spots(scene: &Scene) -> Vec<Spot> {
    (scene.commands().into_iter())
        .filter_map(|command| match command {
            DrawCommand::Fill {
                brush:
                    Brush::Gradient(Gradient {
                        kind: GradientKind::Radial { center, radius },
                        stops,
                        ..
                    }),
                ..
            } => (stops.first()).map(|stop| Spot {
                center,
                radius,
                alpha: stop.color.alpha(),
            }),
            _ => None,
        })
        .collect()
}

fn lit(center: Point, radius: Dp) -> Spot {
    Spot {
        center,
        radius,
        alpha: 1.0,
    }
}

struct LitCards {
    view: View,
    scene: Scene,
    presses: State<u32>,
}

impl LitCards {
    fn shown(effects: impl Fn() -> Vec<Spotlight> + 'static) -> Result<Self, TestError> {
        let presses = State::new(0);
        let counted = presses.clone();
        let view = View::new(crate::platform::fixture::facts(), move |ui| {
            ui.layout(Axis::Vertical, Modifier::new(), |ui| {
                ui.spacer(CARD.width, ABOVE_CARD, Modifier::new());
                let card = (effects().into_iter()).fold(
                    Modifier::new().size(CARD.width, CARD.height),
                    |card, effect| card.hover_effect(effect, Corners::all(12.dp())),
                );
                ui.layout(Axis::Vertical, card, |ui| {
                    let counted = counted.clone();
                    let button =
                        Modifier::new().on_activate(move |_| counted.update(|count| *count += 1));
                    ui.spacer(60.dp(), 40.dp(), button);
                });
            });
        });
        let mut cards = Self {
            view,
            scene: Scene::default(),
            presses,
        };
        cards.frame_at(0)?;
        Ok(cards)
    }

    fn frame_at(&mut self, time_ms: u64) -> TestResult {
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, time_ms)
    }

    fn move_to(&mut self, point: Point) -> TestResult {
        self.view.input(InputEvent::Move(point));
        self.frame_at(0)
    }
}

#[test]
fn a_spotlight_fill_is_centered_at_the_pointer_and_follows_it_over_a_child_until_it_leaves()
-> TestResult {
    let mut cards = LitCards::shown(|| vec![Spotlight::instant(50.dp())])?;
    assert_eq!(spots(&cards.scene), []);
    cards.move_to(at(150.0, 90.0))?;
    assert_eq!(spots(&cards.scene), [lit(at(150.0, 90.0), 50.dp())]);
    cards.move_to(at(20.0, 50.0))?;
    assert_eq!(spots(&cards.scene), [lit(at(20.0, 50.0), 50.dp())]);
    press_and_release_at(&mut cards.view, at(20.0, 50.0));
    cards.frame_at(0)?;
    assert_eq!(cards.presses.get(), 1);
    cards.move_to(OUTSIDE)?;
    assert_eq!(spots(&cards.scene), []);
    Ok(())
}

#[test]
fn several_hover_effects_on_one_node_all_paint_in_the_order_they_were_attached() -> TestResult {
    let mut cards =
        LitCards::shown(|| vec![Spotlight::instant(50.dp()), Spotlight::instant(20.dp())])?;
    cards.move_to(at(100.0, 60.0))?;
    assert_eq!(
        spots(&cards.scene),
        [lit(at(100.0, 60.0), 50.dp()), lit(at(100.0, 60.0), 20.dp())]
    );
    Ok(())
}

#[test]
fn a_hover_effect_fades_out_where_the_pointer_left() -> TestResult {
    let fade = Tween::new(Duration::from_millis(100))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    let mut cards = LitCards::shown(move || {
        vec![Spotlight {
            radius: 50.dp(),
            motion: fade.into(),
        }]
    })?;
    cards.move_to(at(150.0, 90.0))?;
    cards.frame_at(200)?;
    assert_eq!(spots(&cards.scene), [lit(at(150.0, 90.0), 50.dp())]);
    cards.view.input(InputEvent::Move(OUTSIDE));
    cards.frame_at(200)?;
    cards.frame_at(250)?;
    let [Spot { center, alpha, .. }] = spots(&cards.scene).exactly("fading spots")?;
    assert_eq!(center, at(150.0, 90.0));
    assert!((alpha - 0.5).abs() < 1e-6, "{alpha}");
    cards.frame_at(300)?;
    assert_eq!(spots(&cards.scene), []);
    assert!(!cards.view.needs_visual_frame());
    Ok(())
}

#[test]
fn moving_within_nodes_without_hover_effects_asks_for_no_frame() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(CARD.width, CARD.height, Modifier::new());
            let following = Modifier::new().on_hover(|_| {});
            ui.spacer(CARD.width, CARD.height, following);
        });
    });
    let mut scene = Scene::default();
    for [first, second] in [
        [at(10.0, 10.0), at(90.0, 40.0)],
        [at(10.0, 110.0), at(90.0, 140.0)],
    ] {
        view.input(InputEvent::Move(first));
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        view.input(InputEvent::Move(second));
        assert!(!view.needs_visual_frame());
    }
    Ok(())
}

#[test]
fn moving_within_a_hover_effect_repaints_only_its_component_without_composing_again() -> TestResult
{
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            let card = Modifier::new()
                .size(CARD.width, CARD.height)
                .hover_effect(Spotlight::instant(50.dp()), Corners::default());
            ui.scoped("card", card, |_| {});
            ui.scoped("sibling", Modifier::new(), |ui| {
                ui.spacer(CARD.width, CARD.height, Modifier::new());
            });
        });
    });
    let mut scene = Scene::default();
    view.input(InputEvent::Move(at(10.0, 10.0)));
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let before = view.stats();
    view.input(InputEvent::Move(at(90.0, 40.0)));
    assert!(view.needs_visual_frame());
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let after = view.stats();
    assert_eq!(spots(&scene), [lit(at(90.0, 40.0), 50.dp())]);
    assert_eq!(after.root_compositions, before.root_compositions);
    assert_eq!(after.component_compositions, before.component_compositions);
    assert_eq!(after.measured_components, before.measured_components);
    assert_eq!(after.painted_components, before.painted_components + 1);
    assert!(after.reused_components > before.reused_components);
    assert!(!view.needs_visual_frame());
    Ok(())
}

struct Recorded(Rc<RefCell<Vec<(Point, Rect)>>>);

impl HoverEffect for Recorded {
    fn paint(&self, _: &mut Drawing<'_>, shape: &Shape, hover: HoverEffectInput) {
        self.0.borrow_mut().push((hover.pointer, shape.bounds()));
    }
}

#[test]
fn a_scaled_card_receives_the_pointer_in_its_laid_out_coordinates() -> TestResult {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let recorded = seen.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            let card = Modifier::new()
                .visual_scale(crate::constant!(Positive::try_new(0.5)))
                .hover_effect(Recorded(recorded.clone()), Corners::default());
            ui.spacer(100.dp(), 40.dp(), card);
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.input(InputEvent::Move(at(50.0, 20.0)));
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(
        seen.borrow().last(),
        Some(&(
            at(50.0, 20.0),
            Rect::new(Dp::ZERO, Dp::ZERO, 100.dp(), 40.dp())
        ))
    );
    Ok(())
}

#[test]
fn a_hovered_card_keeps_its_spotlight_where_the_pointer_was_until_its_exit_ends() -> TestResult {
    let present = State::new(true);
    let card_present = present.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            if card_present.get() {
                let fade = Tween::new(Duration::from_millis(1000)).easing(Easing::Linear);
                let exit = Transition {
                    bounds: BoundsMotion::Instant,
                    ..Transition::new(fade)
                }
                .exit(Presence::fade());
                let card = (Modifier::new().transition(exit))
                    .hover_effect(Spotlight::instant(50.dp()), Corners::default());
                ui.spacer(CARD.width, CARD.height, card);
            }
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.input(InputEvent::Move(at(150.0, 90.0)));
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(spots(&scene), [lit(at(150.0, 90.0), 50.dp())]);
    present.set(false);
    for ms in [0, 100, 500, 900] {
        advance(&mut scene, &mut view, WINDOW_SIZE, ms)?;
        assert_eq!(spots(&scene), [lit(at(150.0, 90.0), 50.dp())], "{ms}");
    }
    advance(&mut scene, &mut view, WINDOW_SIZE, 1000)?;
    assert_eq!(spots(&scene), []);
    assert!(!view.needs_visual_frame());
    Ok(())
}
