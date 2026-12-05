// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Easing, Tween};
use crate::geometry::{Axis, FinitePoint};
use crate::ui::{HoverInput, HoverPhase};
use std::time::Duration;

const CARD: Size = Size::new(Dp::new(200.0), Dp::new(100.0));
const OUTSIDE: Point = Point::new(Dp::new(400.0), Dp::new(280.0));

fn at(x: f64, y: f64) -> Point {
    Point::new(x.dp(), y.dp())
}

fn hover(phase: HoverPhase, position: Point, size: Size) -> HoverInput {
    HoverInput {
        position,
        size,
        phase,
    }
}

fn recorded(seen: &State<Vec<HoverInput>>) -> impl FnMut(HoverInput) + 'static {
    let seen = seen.clone();
    move |input| seen.update(|inputs| inputs.push(input))
}

fn take(seen: &State<Vec<HoverInput>>) -> Vec<HoverInput> {
    seen.update(std::mem::take)
}

struct Cards {
    view: View,
    scene: Scene,
    card: State<Vec<HoverInput>>,
    button: State<Vec<HoverInput>>,
    presses: State<u32>,
    wheel: State<Vec<Dp>>,
    shown: State<bool>,
    dialog: State<bool>,
}

impl Cards {
    fn shown(sibling: Modifier) -> Result<Self, TestError> {
        let (card, button) = (State::new(Vec::new()), State::new(Vec::new()));
        let (presses, wheel) = (State::new(0), State::new(Vec::new()));
        let (shown, dialog) = (State::new(true), State::new(false));
        let (card_seen, button_seen, counted, wheeled, card_shown, dialog_open) = (
            card.clone(),
            button.clone(),
            presses.clone(),
            wheel.clone(),
            shown.clone(),
            dialog.clone(),
        );
        let view = View::new(crate::platform::fixture::facts(), move |ui| {
            let wheeled = wheeled.clone();
            let panel = (Modifier::new().gap(20.dp()))
                .on_scroll(move |delta| wheeled.update(|deltas| deltas.push(delta)));
            ui.layout(Axis::Vertical, panel, |ui| {
                if card_shown.get() {
                    let card = (Modifier::new().tag("card"))
                        .size(CARD.width, CARD.height)
                        .on_hover(recorded(&card_seen));
                    ui.layout(Axis::Vertical, card, |ui| {
                        let counted = counted.clone();
                        let button = (Modifier::new().tag("button").tooltip("Open"))
                            .on_activate(move |_| counted.update(|count| *count += 1))
                            .on_hover(recorded(&button_seen));
                        ui.spacer(60.dp(), 40.dp(), button);
                    });
                }
                let sibling_modifier =
                    (Modifier::new().tag("sibling").on_activate(|_| {})).then(sibling.clone());
                ui.spacer(CARD.width, CARD.height, sibling_modifier);
                if dialog_open.get() {
                    ui.spacer(CARD.width, 40.dp(), Modifier::new().modal());
                }
            });
        });
        let mut cards = Self {
            view,
            scene: Scene::default(),
            card,
            button,
            presses,
            wheel,
            shown,
            dialog,
        };
        cards.frame()?;
        Ok(cards)
    }

    fn frame(&mut self) -> TestResult {
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, 0)
    }

    fn move_to(&mut self, point: Point) -> TestResult {
        self.view.input(InputEvent::Move(point));
        self.frame()
    }
}

#[test]
fn moving_over_a_card_reports_entered_moved_and_left_in_its_own_coordinates() -> TestResult {
    let mut cards = Cards::shown(Modifier::new())?;
    for point in [
        at(150.0, 80.0),
        at(160.0, 90.0),
        at(160.0, 90.0),
        OUTSIDE,
        OUTSIDE,
    ] {
        cards.move_to(point)?;
    }
    assert_eq!(
        take(&cards.card),
        [
            hover(HoverPhase::Entered, at(150.0, 80.0), CARD),
            hover(HoverPhase::Moved, at(160.0, 90.0), CARD),
            hover(HoverPhase::Left, at(160.0, 90.0), CARD),
        ]
    );
    Ok(())
}

#[test]
fn a_card_follows_the_pointer_over_its_button_while_the_button_still_activates() -> TestResult {
    let mut cards = Cards::shown(Modifier::new())?;
    cards.move_to(at(30.0, 20.0))?;
    press_and_release_at(&mut cards.view, at(30.0, 20.0));
    cards.frame()?;
    cards.move_to(at(40.0, 25.0))?;
    cards.move_to(at(150.0, 80.0))?;
    assert_eq!(cards.presses.get(), 1);
    assert_eq!(
        take(&cards.card),
        [
            hover(HoverPhase::Entered, at(30.0, 20.0), CARD),
            hover(HoverPhase::Moved, at(40.0, 25.0), CARD),
            hover(HoverPhase::Moved, at(150.0, 80.0), CARD),
        ]
    );
    let button = Size::new(60.dp(), 40.dp());
    assert_eq!(
        take(&cards.button),
        [
            hover(HoverPhase::Entered, at(30.0, 20.0), button),
            hover(HoverPhase::Moved, at(40.0, 25.0), button),
            hover(HoverPhase::Left, at(40.0, 25.0), button),
        ]
    );
    Ok(())
}

#[test]
fn the_button_in_a_hovered_card_keeps_its_hover_state_and_tooltip() -> TestResult {
    let mut cards = Cards::shown(Modifier::new())?;
    cards.move_to(at(30.0, 20.0))?;
    assert_eq!(
        cards.view.tagged_state(&"button")?.pointer.hover,
        crate::style::HoverState::OverNode
    );
    let button = (cards.view.nodes.iter())
        .find(|node| node.has_tag(&"button"))
        .required("a node tagged button")?
        .id;
    assert_eq!(cards.view.routing.shown_tooltip(), Some(button));
    Ok(())
}

#[test]
fn the_wheel_over_a_hovered_card_scrolls_the_panel_behind_it() -> TestResult {
    let mut cards = Cards::shown(Modifier::new())?;
    cards.move_to(at(150.0, 80.0))?;
    cards.view.input(InputEvent::Scroll {
        at: at(150.0, 80.0),
        delta: Point::new(Dp::ZERO, 24.dp()),
    });
    assert_eq!(cards.wheel.get(), [24.dp()]);
    assert_eq!(
        take(&cards.card),
        [hover(HoverPhase::Entered, at(150.0, 80.0), CARD)]
    );
    Ok(())
}

#[test]
fn a_touch_over_the_card_is_not_a_hover() -> TestResult {
    let mut cards = Cards::shown(Modifier::new())?;
    cards
        .view
        .input(InputEvent::TouchDown(finger(1, at(150.0, 80.0))));
    cards
        .view
        .input(InputEvent::TouchMove(finger(1, at(160.0, 90.0))));
    cards.frame()?;
    assert_eq!(take(&cards.card), []);
    Ok(())
}

fn ends_the_hover(end: impl FnOnce(&mut Cards)) -> TestResult {
    let mut cards = Cards::shown(Modifier::new())?;
    cards.move_to(at(150.0, 80.0))?;
    end(&mut cards);
    cards.frame()?;
    cards.frame()?;
    assert_eq!(
        take(&cards.card),
        [
            hover(HoverPhase::Entered, at(150.0, 80.0), CARD),
            hover(HoverPhase::Left, at(150.0, 80.0), CARD),
        ]
    );
    Ok(())
}

#[test]
fn leaving_the_surface_ends_the_hover_of_the_card() -> TestResult {
    ends_the_hover(|cards| cards.view.input(InputEvent::Leave))
}

#[test]
fn a_cancelled_pointer_ends_the_hover_of_the_card() -> TestResult {
    ends_the_hover(|cards| cards.view.input(InputEvent::CancelPointer))
}

#[test]
fn losing_window_focus_ends_the_hover_of_the_card() -> TestResult {
    ends_the_hover(|cards| cards.view.input(InputEvent::WindowFocus(false)))
}

#[test]
fn removing_the_card_under_the_pointer_ends_its_hover() -> TestResult {
    ends_the_hover(|cards| cards.shown.set(false))
}

#[test]
fn a_dialog_opened_beside_the_card_ends_its_hover() -> TestResult {
    ends_the_hover(|cards| cards.dialog.set(true))
}

#[test]
fn a_sibling_painted_over_the_card_covers_it_from_the_hover() -> TestResult {
    let mut cards = Cards::shown(Modifier::new().offset(Dp::ZERO, (-60).dp()))?;
    cards.move_to(at(150.0, 80.0))?;
    assert_eq!(take(&cards.card), []);
    cards.move_to(at(150.0, 30.0))?;
    cards.move_to(at(150.0, 70.0))?;
    assert_eq!(
        take(&cards.card),
        [
            hover(HoverPhase::Entered, at(150.0, 30.0), CARD),
            hover(HoverPhase::Left, at(150.0, 30.0), CARD),
        ]
    );
    Ok(())
}

#[test]
fn a_disabled_card_does_not_follow_the_pointer() -> TestResult {
    let seen = State::new(Vec::new());
    let card_seen = seen.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let card = (Modifier::new().size(CARD.width, CARD.height))
            .on_hover(recorded(&card_seen))
            .enabled(false);
        ui.spacer(CARD.width, CARD.height, card);
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.input(InputEvent::Move(at(50.0, 50.0)));
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(take(&seen), []);
    Ok(())
}

fn followed_card(card: Modifier, pointer: Point) -> Result<Vec<HoverInput>, TestError> {
    let seen = State::new(Vec::new());
    let card_seen = seen.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            let card = card.clone().on_hover(recorded(&card_seen));
            ui.spacer(100.dp(), 40.dp(), card);
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.record_presentation(Duration::from_millis(500));
    view.input(InputEvent::Move(pointer));
    Ok(take(&seen))
}

#[test]
fn an_offset_card_reports_positions_from_its_moved_corner() -> TestResult {
    let card = Modifier::new().offset(30.dp(), 20.dp());
    assert_eq!(
        followed_card(card, at(120.0, 50.0))?,
        [hover(
            HoverPhase::Entered,
            at(90.0, 30.0),
            Size::new(100.dp(), 40.dp())
        )]
    );
    Ok(())
}

#[test]
fn a_scaled_card_reports_positions_in_its_laid_out_coordinates() -> TestResult {
    let card = Modifier::new().visual_scale(crate::constant!(Positive::try_new(0.5)));
    assert_eq!(
        followed_card(card, at(30.0, 15.0))?,
        [hover(
            HoverPhase::Entered,
            at(10.0, 10.0),
            Size::new(100.dp(), 40.dp())
        )]
    );
    Ok(())
}

#[test]
fn a_sliding_card_reports_positions_where_it_was_shown() -> TestResult {
    let slide = Tween::new(Duration::from_millis(1000))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    let by = crate::constant!(FinitePoint::try_new(Point::new(Dp::new(200.0), Dp::ZERO)));
    let card =
        Modifier::new().transition(Transition::new(slide).enter(Presence::default().slide(by)));
    assert_eq!(
        followed_card(card, at(150.0, 30.0))?,
        [hover(
            HoverPhase::Entered,
            at(50.0, 30.0),
            Size::new(100.dp(), 40.dp())
        )]
    );
    Ok(())
}

#[test]
fn a_retained_card_keeps_following_the_pointer_across_reused_paintings() -> TestResult {
    let seen = State::new(Vec::new());
    let card_seen = seen.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let card = (Modifier::new().size(CARD.width, CARD.height)).on_hover(recorded(&card_seen));
        ui.scoped("card", card, |_| {});
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    for point in [at(10.0, 10.0), at(20.0, 30.0), OUTSIDE] {
        view.input(InputEvent::Move(point));
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    }
    assert!(view.stats().reused_components > 0);
    assert_eq!(
        take(&seen),
        [
            hover(HoverPhase::Entered, at(10.0, 10.0), CARD),
            hover(HoverPhase::Moved, at(20.0, 30.0), CARD),
            hover(HoverPhase::Left, at(20.0, 30.0), CARD),
        ]
    );
    Ok(())
}
