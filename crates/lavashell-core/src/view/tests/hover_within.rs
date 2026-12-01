// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::style::{HoverState, InteractionState};

#[derive(Clone, Copy)]
enum ButtonPlace {
    InCard,
    InDialogInCard,
}

struct Cards {
    view: View,
    scene: Scene,
    tracked: State<InteractionState>,
    panel_presses: State<u32>,
    sibling_dialog: State<bool>,
}

impl Cards {
    fn shown(card: Modifier, place: ButtonPlace) -> Result<Self, TestError> {
        let tracked = State::new(InteractionState::default());
        let panel_presses = State::new(0);
        let sibling_dialog = State::new(false);
        let (observed, counted, dialog_open) = (
            tracked.clone(),
            panel_presses.clone(),
            sibling_dialog.clone(),
        );
        let view = View::new(crate::platform::fixture::facts(), move |ui| {
            let card = card.clone().track_interaction(observed.clone());
            let counted = counted.clone();
            let panel = (Modifier::new().tag("panel").gap(20.dp()))
                .on_activate(move |_| counted.update(|presses| *presses += 1));
            ui.layout(Axis::Vertical, panel, |ui| {
                ui.layout(Axis::Vertical, card.size(200.dp(), 100.dp()), |ui| {
                    ui.layout(Axis::Horizontal, Modifier::new().gap(20.dp()), |ui| {
                        let place_button =
                            |ui: &mut Ui, tag| ui.spacer(60.dp(), 40.dp(), button(tag));
                        match place {
                            ButtonPlace::InCard => {
                                place_button(ui, "button");
                                place_button(ui, "other button");
                            }
                            ButtonPlace::InDialogInCard => {
                                let dialog = Modifier::new().tag("dialog").modal();
                                ui.layout(Axis::Vertical, dialog, |ui| place_button(ui, "button"));
                            }
                        }
                    });
                });
                ui.spacer(200.dp(), 100.dp(), button("sibling"));
                if dialog_open.get() {
                    let dialog = Modifier::new().tag("sibling dialog").modal();
                    ui.spacer(200.dp(), 40.dp(), dialog);
                }
            });
        });
        let mut cards = Self {
            view,
            scene: Scene::default(),
            tracked,
            panel_presses,
            sibling_dialog,
        };
        cards.frame()?;
        Ok(cards)
    }

    fn frame(&mut self) -> TestResult {
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, 0)
    }

    fn move_to(&mut self, at: Point) -> TestResult {
        self.view.input(InputEvent::Move(at));
        self.frame()
    }

    fn hover(&mut self, tag: &'static str) -> TestResult {
        self.move_to(self.view.tagged_center(&tag)?)
    }

    fn hover_of(&self, tag: &'static str) -> Result<HoverState, TestError> {
        Ok(self.view.tagged_state(&tag)?.pointer.hover)
    }

    fn empty_card_area(&self) -> Result<Point, TestError> {
        let card = self.view.tagged_bounds(&"card")?;
        Ok(Point::new(card.x + 150.dp(), card.y + 80.dp()))
    }

    fn gap_below_card(&self) -> Result<Point, TestError> {
        let card = self.view.tagged_bounds(&"card")?;
        Ok(Point::new(
            card.x + 100.dp(),
            card.y + card.height + 10.dp(),
        ))
    }

    fn button_center(&self) -> Result<Point, TestError> {
        self.view.tagged_center(&"button")
    }
}

fn button(tag: &'static str) -> Modifier {
    Modifier::new().tag(tag).on_activate(|_| {})
}

fn pressable_card() -> Modifier {
    Modifier::new().tag("card").on_activate(|_| {})
}

const OUTSIDE: Point = Point::new(Dp::new(400.0), Dp::new(280.0));

#[test]
fn a_card_is_hovered_within_while_the_pointer_is_over_its_button() -> TestResult {
    let mut cards = Cards::shown(pressable_card(), ButtonPlace::InCard)?;
    cards.hover("button")?;
    assert_eq!(cards.hover_of("button")?, HoverState::OverNode);
    assert_eq!(cards.hover_of("card")?, HoverState::OverDescendant);
    let card = cards.view.tagged_state(&"card")?.pointer;
    assert!(card.is_hovered_within() && !card.is_hovered());
    Ok(())
}

#[test]
fn moving_from_the_button_onto_the_card_makes_the_card_the_hovered_node() -> TestResult {
    let mut cards = Cards::shown(pressable_card(), ButtonPlace::InCard)?;
    cards.hover("button")?;
    cards.move_to(cards.empty_card_area()?)?;
    assert_eq!(cards.hover_of("button")?, HoverState::Elsewhere);
    assert_eq!(cards.hover_of("card")?, HoverState::OverNode);
    let card = cards.view.tagged_state(&"card")?.pointer;
    assert!(card.is_hovered_within() && card.is_hovered());
    Ok(())
}

#[test]
fn leaving_the_card_from_its_button_ends_its_hover_within_and_asks_for_a_frame() -> TestResult {
    let mut cards = Cards::shown(pressable_card(), ButtonPlace::InCard)?;
    cards.hover("button")?;
    assert!(!cards.view.needs_visual_frame());
    cards.view.input(InputEvent::Move(OUTSIDE));
    assert!(cards.view.needs_visual_frame());
    assert_eq!(cards.hover_of("card")?, HoverState::Elsewhere);
    assert_eq!(cards.hover_of("button")?, HoverState::Elsewhere);
    Ok(())
}

#[test]
fn the_tracked_interaction_of_the_card_follows_the_hover_of_its_button() -> TestResult {
    let mut cards = Cards::shown(pressable_card(), ButtonPlace::InCard)?;
    let mut seen = Vec::new();
    cards.hover("button")?;
    seen.push(cards.tracked.get().pointer.hover);
    cards.move_to(cards.empty_card_area()?)?;
    seen.push(cards.tracked.get().pointer.hover);
    cards.hover("button")?;
    seen.push(cards.tracked.get().pointer.hover);
    cards.move_to(OUTSIDE)?;
    seen.push(cards.tracked.get().pointer.hover);
    assert_eq!(
        seen,
        [
            HoverState::OverDescendant,
            HoverState::OverNode,
            HoverState::OverDescendant,
            HoverState::Elsewhere,
        ]
    );
    Ok(())
}

fn display_only_card() -> Modifier {
    Modifier::new().tag("card")
}

#[test]
fn a_card_without_input_handlers_stays_hovered_within_from_its_button_to_its_padding() -> TestResult
{
    let mut cards = Cards::shown(display_only_card(), ButtonPlace::InCard)?;
    let mut seen = Vec::new();
    cards.hover("button")?;
    seen.push((cards.tracked.get().pointer.hover, cards.hover_of("button")?));
    cards.move_to(cards.empty_card_area()?)?;
    seen.push((cards.tracked.get().pointer.hover, cards.hover_of("button")?));
    cards.hover("other button")?;
    seen.push((cards.tracked.get().pointer.hover, cards.hover_of("button")?));
    cards.move_to(OUTSIDE)?;
    seen.push((cards.tracked.get().pointer.hover, cards.hover_of("button")?));
    assert_eq!(
        seen,
        [
            (HoverState::OverDescendant, HoverState::OverNode),
            (HoverState::OverNode, HoverState::Elsewhere),
            (HoverState::OverDescendant, HoverState::Elsewhere),
            (HoverState::Elsewhere, HoverState::Elsewhere),
        ]
    );
    Ok(())
}

#[test]
fn moving_between_the_panel_and_the_padding_of_a_card_without_input_handlers_asks_for_a_frame()
-> TestResult {
    let mut cards = Cards::shown(display_only_card(), ButtonPlace::InCard)?;
    cards.move_to(cards.gap_below_card()?)?;
    assert_eq!(cards.hover_of("panel")?, HoverState::OverNode);
    for (at, hover) in [
        (cards.empty_card_area()?, HoverState::OverNode),
        (cards.gap_below_card()?, HoverState::Elsewhere),
    ] {
        cards.view.input(InputEvent::Move(at));
        assert!(cards.view.needs_visual_frame());
        cards.frame()?;
        assert_eq!(cards.tracked.get().pointer.hover, hover);
        assert_eq!(cards.hover_of("panel")?, HoverState::OverNode);
    }
    Ok(())
}

#[test]
fn a_retained_card_without_input_handlers_follows_the_hover_of_its_padding() -> TestResult {
    let tracked = State::new(InteractionState::default());
    let observed = tracked.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let card = display_only_card().track_interaction(observed.clone());
        ui.scoped("card", card.size(200.dp(), 100.dp()), |_| {});
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let mut seen = Vec::new();
    for at in [view.tagged_center(&"card")?, OUTSIDE] {
        view.input(InputEvent::Move(at));
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        seen.push(tracked.get().pointer.hover);
    }
    assert_eq!(seen, [HoverState::OverNode, HoverState::Elsewhere]);
    Ok(())
}

#[test]
fn a_press_on_a_card_without_input_handlers_reaches_the_pressable_panel_behind_it() -> TestResult {
    let mut cards = Cards::shown(display_only_card(), ButtonPlace::InCard)?;
    let padding = cards.empty_card_area()?;
    press_and_release_at(&mut cards.view, padding);
    cards.frame()?;
    assert_eq!(cards.panel_presses.get(), 1);
    assert_eq!(cards.hover_of("card")?, HoverState::OverNode);
    assert_eq!(cards.hover_of("panel")?, HoverState::OverNode);
    Ok(())
}

fn open_a_dialog_beside_the_hovered_card(
    hovered_point: impl Fn(&Cards) -> Result<Point, TestError>,
) -> TestResult {
    let mut cards = Cards::shown(display_only_card(), ButtonPlace::InCard)?;
    cards.move_to(hovered_point(&cards)?)?;
    assert!(cards.tracked.get().pointer.is_hovered_within());
    cards.sibling_dialog.set(true);
    cards.frame()?;
    assert_eq!(cards.hover_of("card")?, HoverState::Elsewhere);
    assert_eq!(cards.hover_of("button")?, HoverState::Elsewhere);
    assert_eq!(cards.tracked.get().pointer.hover, HoverState::Elsewhere);
    Ok(())
}

#[test]
fn a_dialog_opened_beside_the_card_ends_the_hover_of_its_button() -> TestResult {
    open_a_dialog_beside_the_hovered_card(Cards::button_center)
}

#[test]
fn a_dialog_opened_beside_the_card_ends_the_hover_of_its_padding() -> TestResult {
    open_a_dialog_beside_the_hovered_card(Cards::empty_card_area)
}

#[test]
fn a_sibling_of_the_card_is_not_hovered_within() -> TestResult {
    let mut cards = Cards::shown(pressable_card(), ButtonPlace::InCard)?;
    cards.hover("button")?;
    assert_eq!(cards.hover_of("sibling")?, HoverState::Elsewhere);
    cards.hover("sibling")?;
    assert_eq!(cards.hover_of("sibling")?, HoverState::OverNode);
    assert_eq!(cards.hover_of("card")?, HoverState::Elsewhere);
    Ok(())
}

#[test]
fn a_disabled_card_is_not_hovered_within_while_the_pointer_is_over_its_button() -> TestResult {
    let mut cards = Cards::shown(pressable_card().enabled(false), ButtonPlace::InCard)?;
    cards.hover("button")?;
    let card = cards.view.tagged_state(&"card")?;
    assert!(card.disabled);
    assert_eq!(card.pointer.hover, HoverState::Elsewhere);
    assert_eq!(cards.tracked.get().pointer.hover, HoverState::Elsewhere);
    Ok(())
}

#[test]
fn hover_within_stops_at_the_modal_around_the_hovered_button() -> TestResult {
    let mut cards = Cards::shown(pressable_card(), ButtonPlace::InDialogInCard)?;
    cards.hover("button")?;
    assert_eq!(cards.hover_of("button")?, HoverState::OverNode);
    assert_eq!(cards.hover_of("dialog")?, HoverState::OverDescendant);
    assert_eq!(cards.hover_of("card")?, HoverState::Elsewhere);
    assert_eq!(cards.tracked.get().pointer.hover, HoverState::Elsewhere);
    Ok(())
}
