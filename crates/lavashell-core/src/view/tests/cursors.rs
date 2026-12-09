// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::ui::{Activation, PointerInput, PointerPhase};

const OUTSIDE_THE_LAYOUT: Point = Point::new(Dp::new(400.0), Dp::new(250.0));

fn view_after_first_frame(compose: impl FnMut(&mut Ui) + 'static) -> Result<View, TestError> {
    let mut view = View::new(crate::platform::fixture::facts(), compose);
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    Ok(view)
}

fn cursor_at(view: &mut View, at: Point) -> ShownCursor {
    view.input(InputEvent::Move(at));
    view.cursor()
}

fn cursor_over(view: &mut View, tag: &'static str) -> Result<ShownCursor, TestError> {
    Ok(cursor_at(view, view.tagged_center(&tag)?))
}

fn near_top_left(view: &View, tag: &'static str) -> Result<Point, TestError> {
    let bounds = view.tagged_bounds(&tag)?;
    Ok(Point::new(bounds.x + 5.dp(), bounds.y + 5.dp()))
}

fn count_activations(count: &State<u32>) -> impl FnMut(Activation) + 'static {
    let count = count.clone();
    move |_| count.update(|activations| *activations += 1)
}

#[test]
fn a_pointer_listener_given_the_default_cursor_shows_it_and_still_receives_the_press() -> TestResult
{
    let presses = State::new(0);
    let counted = presses.clone();
    let mut view = view_after_first_frame(move |ui| {
        let counted = counted.clone();
        let scrim = Modifier::new()
            .tag("scrim")
            .fill_max_width()
            .fill_max_height()
            .on_pointer(move |input: PointerInput| {
                if matches!(input.phase, PointerPhase::Pressed) {
                    counted.update(|count| *count += 1);
                }
            })
            .cursor(Cursor::Default);
        ui.spacer(Dp::ZERO, Dp::ZERO, scrim);
    })?;
    assert_eq!(
        cursor_over(&mut view, "scrim")?,
        ShownCursor::Own(Cursor::Default)
    );
    press_and_release(&mut view, &"scrim")?;
    assert_eq!(presses.get(), 1);
    Ok(())
}

#[test]
fn a_pointer_listener_shows_the_cursor_given_to_it_and_the_pointer_cursor_without_one() -> TestResult
{
    let mut view = view_after_first_frame(|ui| {
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            let plain = Modifier::new().tag("plain").on_pointer(|_| {});
            ui.spacer(40.dp(), 40.dp(), plain);
            let given = (Modifier::new().tag("given").on_pointer(|_| {}))
                .cursor(Cursor::Resize(ResizeEdge::Right));
            ui.spacer(40.dp(), 40.dp(), given);
            let button = Modifier::new().tag("button").on_activate(|_| {});
            ui.spacer(40.dp(), 40.dp(), button);
        });
    })?;
    assert_eq!(
        cursor_over(&mut view, "plain")?,
        ShownCursor::Own(Cursor::Pointer)
    );
    let given = cursor_over(&mut view, "given")?;
    assert_eq!(given, ShownCursor::Own(Cursor::Resize(ResizeEdge::Right)));
    assert_eq!(
        cursor_over(&mut view, "button")?,
        ShownCursor::Own(Cursor::Pointer)
    );
    Ok(())
}

#[test]
fn text_shows_the_text_cursor_unless_it_is_given_another_cursor() -> TestResult {
    let mut view = view_after_first_frame(|ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            let field = Modifier::new().size(200.dp(), 40.dp());
            let options = TextFieldOptions::default;
            ui.text_input(String::new(), options(), field.clone().tag("field"), |_| {});
            let given = field.tag("given field").cursor(Cursor::Default);
            ui.text_input(String::new(), options(), given, |_| {});
            let words = Modifier::new().user_select(true);
            ui.text("words", words.clone().tag("words"));
            ui.text("words", words.tag("given words").cursor(Cursor::Pointer));
        });
    })?;
    assert_eq!(
        cursor_over(&mut view, "field")?,
        ShownCursor::Own(Cursor::Text)
    );
    assert_eq!(
        cursor_over(&mut view, "given field")?,
        ShownCursor::Own(Cursor::Default)
    );
    assert_eq!(
        cursor_over(&mut view, "words")?,
        ShownCursor::Own(Cursor::Text)
    );
    assert_eq!(
        cursor_over(&mut view, "given words")?,
        ShownCursor::Own(Cursor::Pointer)
    );
    Ok(())
}

#[test]
fn a_node_without_input_shows_its_cursor_over_a_button_below_it_and_passes_the_press() -> TestResult
{
    let activations = State::new(0);
    let counted = activations.clone();
    let mut view = view_after_first_frame(move |ui| {
        let activate = count_activations(&counted);
        ui.layout(Axis::Horizontal, Modifier::new().padding(40.dp()), |ui| {
            let button = Modifier::new().tag("button").on_activate(activate);
            ui.spacer(80.dp(), 40.dp(), button);
            let badge = Modifier::new().tag("badge").offset(-60.dp(), 10.dp());
            ui.spacer(40.dp(), 20.dp(), badge.cursor(Cursor::Default));
        });
    })?;
    let badge = view.tagged_center(&"badge")?;
    assert_eq!(
        cursor_at(&mut view, badge),
        ShownCursor::Own(Cursor::Default)
    );
    view.input(InputEvent::Press(badge));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Default));
    view.input(InputEvent::Release(badge));
    assert_eq!(activations.get(), 1);
    let beside_the_badge = near_top_left(&view, "button")?;
    assert_eq!(
        cursor_at(&mut view, beside_the_badge),
        ShownCursor::Own(Cursor::Pointer)
    );
    view.input(InputEvent::Press(beside_the_badge));
    assert_eq!(
        cursor_at(&mut view, badge),
        ShownCursor::Own(Cursor::Default)
    );
    assert_eq!(
        cursor_at(&mut view, OUTSIDE_THE_LAYOUT),
        ShownCursor::Own(Cursor::Pointer)
    );
    Ok(())
}

#[test]
fn a_node_without_input_inside_a_clickable_card_shows_its_cursor_and_passes_the_press_to_the_card()
-> TestResult {
    let activations = State::new(0);
    let counted = activations.clone();
    let mut view = view_after_first_frame(move |ui| {
        let card =
            (Modifier::new().tag("card").padding(20.dp())).on_activate(count_activations(&counted));
        ui.layout(Axis::Horizontal, card, |ui| {
            let label = Modifier::new().tag("label").cursor(Cursor::Text);
            ui.spacer(40.dp(), 40.dp(), label);
        });
    })?;
    let label = view.tagged_center(&"label")?;
    assert_eq!(cursor_at(&mut view, label), ShownCursor::Own(Cursor::Text));
    view.input(InputEvent::Press(label));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    view.input(InputEvent::Release(label));
    assert_eq!(activations.get(), 1);
    view.input(InputEvent::Press(label));
    let in_card_padding = near_top_left(&view, "card")?;
    assert_eq!(
        cursor_at(&mut view, in_card_padding),
        ShownCursor::Own(Cursor::Pointer)
    );
    assert_eq!(
        cursor_at(&mut view, OUTSIDE_THE_LAYOUT),
        ShownCursor::Own(Cursor::Pointer)
    );
    view.input(InputEvent::Release(OUTSIDE_THE_LAYOUT));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Default));
    Ok(())
}

#[test]
fn an_interactive_child_shows_its_own_cursor_over_the_cursor_of_its_parent() -> TestResult {
    let mut view = view_after_first_frame(|ui| {
        let panel = Modifier::new().tag("panel").padding(20.dp());
        ui.layout(Axis::Horizontal, panel.cursor(Cursor::Text), |ui| {
            let button = Modifier::new().tag("button").on_activate(|_| {});
            ui.spacer(40.dp(), 40.dp(), button);
        });
    })?;
    assert_eq!(
        cursor_over(&mut view, "button")?,
        ShownCursor::Own(Cursor::Pointer)
    );
    let in_panel_padding = near_top_left(&view, "panel")?;
    assert_eq!(
        cursor_at(&mut view, in_panel_padding),
        ShownCursor::Own(Cursor::Text)
    );
    Ok(())
}

#[test]
fn a_captured_node_keeps_its_cursor_while_the_pointer_drags_over_other_nodes() -> TestResult {
    let mut view = view_after_first_frame(|ui| {
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            let handle = (Modifier::new().tag("handle"))
                .on_drag(Axis::Horizontal, |_| {})
                .cursor(Cursor::Resize(ResizeEdge::Right));
            ui.spacer(40.dp(), 40.dp(), handle);
            let button = Modifier::new().tag("button").on_activate(|_| {});
            ui.spacer(80.dp(), 40.dp(), button);
            let words = Modifier::new().tag("words").cursor(Cursor::Text);
            ui.spacer(80.dp(), 40.dp(), words);
        });
    })?;
    let dragged = Cursor::Resize(ResizeEdge::Right);
    let (handle, words) = (
        view.tagged_center(&"handle")?,
        view.tagged_center(&"words")?,
    );
    view.input(InputEvent::Move(handle));
    view.input(InputEvent::Press(handle));
    assert_eq!(cursor_over(&mut view, "button")?, ShownCursor::Own(dragged));
    assert!(view.tagged_state(&"handle")?.pointer.captured);
    assert_eq!(cursor_at(&mut view, words), ShownCursor::Own(dragged));
    let outside = Point::new(words.x, 200.dp());
    assert_eq!(cursor_at(&mut view, outside), ShownCursor::Own(dragged));
    view.input(InputEvent::Move(words));
    view.input(InputEvent::Release(words));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    Ok(())
}

#[test]
fn a_disabled_node_shows_no_cursor_of_its_own() -> TestResult {
    let mut view = view_after_first_frame(|ui| {
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            let listener = (Modifier::new().tag("listener").on_pointer(|_| {}))
                .cursor(Cursor::Text)
                .enabled(false);
            ui.spacer(40.dp(), 40.dp(), listener);
            let area = Modifier::new().tag("area").cursor(Cursor::Text);
            ui.spacer(40.dp(), 40.dp(), area.enabled(false));
            let disabled = Modifier::new().enabled(false);
            ui.layout(Axis::Horizontal, disabled, |ui| {
                let inner = Modifier::new().tag("inner").cursor(Cursor::Text);
                ui.spacer(40.dp(), 40.dp(), inner);
            });
        });
    })?;
    for tag in ["listener", "area", "inner"] {
        assert_eq!(
            cursor_over(&mut view, tag)?,
            ShownCursor::Own(Cursor::Default),
            "{tag}"
        );
    }
    Ok(())
}

#[test]
fn an_open_modal_shuts_off_the_cursor_of_a_node_outside_it() -> TestResult {
    let open = State::new(false);
    let modal = open.clone();
    let mut view = view_after_first_frame(move |ui| {
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            let area = Modifier::new().tag("area").cursor(Cursor::Text);
            ui.spacer(80.dp(), 40.dp(), area);
            if modal.get() {
                ui.spacer(80.dp(), 40.dp(), Modifier::new().modal());
            }
        });
    })?;
    assert_eq!(
        cursor_over(&mut view, "area")?,
        ShownCursor::Own(Cursor::Text)
    );
    open.set(true);
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(
        cursor_over(&mut view, "area")?,
        ShownCursor::Own(Cursor::Default)
    );
    Ok(())
}

#[test]
fn a_component_painted_from_its_earlier_frame_keeps_its_cursor_and_a_recomposed_one_takes_the_new_one()
-> TestResult {
    let cursor = State::new(Cursor::Text);
    let read = cursor.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let read = read.clone();
        ui.scoped("bar", Modifier::new(), move |ui| {
            let area = Modifier::new().tag("area").cursor(read.get());
            ui.spacer(40.dp(), 40.dp(), area);
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(
        cursor_over(&mut view, "area")?,
        ShownCursor::Own(Cursor::Text)
    );
    view.invalidate();
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(view.stats().reused_components, 1);
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    cursor.set(Cursor::Pointer);
    advance(&mut scene, &mut view, WINDOW_SIZE, 32)?;
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Pointer));
    Ok(())
}

#[test]
fn a_node_without_input_shows_its_cursor_over_the_cursor_of_its_parent_without_input() -> TestResult
{
    let mut view = view_after_first_frame(|ui| {
        let panel = Modifier::new().tag("panel").padding(20.dp());
        ui.layout(Axis::Horizontal, panel.cursor(Cursor::Text), |ui| {
            let inner = Modifier::new()
                .tag("inner")
                .cursor(Cursor::Resize(ResizeEdge::Right));
            ui.spacer(40.dp(), 40.dp(), inner);
        });
    })?;
    let inner = cursor_over(&mut view, "inner")?;
    assert_eq!(inner, ShownCursor::Own(Cursor::Resize(ResizeEdge::Right)));
    let in_panel_padding = near_top_left(&view, "panel")?;
    assert_eq!(
        cursor_at(&mut view, in_panel_padding),
        ShownCursor::Own(Cursor::Text)
    );
    Ok(())
}

#[test]
fn a_node_without_input_inside_a_pointer_listener_shows_its_cursor_while_hovered_and_pressed()
-> TestResult {
    let mut view = view_after_first_frame(|ui| {
        let listener = (Modifier::new().tag("listener").padding(20.dp())).on_pointer(|_| {});
        ui.layout(Axis::Horizontal, listener, |ui| {
            let label = Modifier::new().tag("label").cursor(Cursor::Text);
            ui.spacer(40.dp(), 40.dp(), label);
        });
    })?;
    let label = view.tagged_center(&"label")?;
    assert_eq!(cursor_at(&mut view, label), ShownCursor::Own(Cursor::Text));
    view.input(InputEvent::Press(label));
    assert!(view.tagged_state(&"listener")?.pointer.captured);
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    let in_listener_padding = near_top_left(&view, "listener")?;
    assert_eq!(
        cursor_at(&mut view, in_listener_padding),
        ShownCursor::Own(Cursor::Pointer)
    );
    assert_eq!(cursor_at(&mut view, label), ShownCursor::Own(Cursor::Text));
    assert_eq!(
        cursor_at(&mut view, OUTSIDE_THE_LAYOUT),
        ShownCursor::Own(Cursor::Pointer)
    );
    Ok(())
}

#[test]
fn a_hovered_node_without_input_that_goes_away_hands_the_cursor_to_what_lies_below_it() -> TestResult
{
    let shown = State::new(true);
    let read = shown.clone();
    let mut view = view_after_first_frame(move |ui| {
        ui.layout(Axis::Horizontal, Modifier::new().padding(40.dp()), |ui| {
            let button = Modifier::new().tag("button").on_activate(|_| {});
            ui.spacer(80.dp(), 40.dp(), button);
            ui.spacer(80.dp(), 40.dp(), Modifier::new().tag("blank"));
            if read.get() {
                let badge = Modifier::new().tag("badge").offset(-140.dp(), 10.dp());
                ui.spacer(40.dp(), 20.dp(), badge.cursor(Cursor::Text));
                let note = Modifier::new().tag("note").offset(-80.dp(), Dp::ZERO);
                ui.spacer(40.dp(), 40.dp(), note.cursor(Cursor::Text));
            }
        });
    })?;
    let mut scene = Scene::default();
    for (tag, below) in [("badge", Cursor::Pointer), ("note", Cursor::Default)] {
        shown.set(true);
        advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
        assert_eq!(
            cursor_over(&mut view, tag)?,
            ShownCursor::Own(Cursor::Text),
            "{tag}"
        );
        shown.set(false);
        advance(&mut scene, &mut view, WINDOW_SIZE, 32)?;
        assert_eq!(view.cursor(), ShownCursor::Own(below), "{tag}");
    }
    Ok(())
}

#[test]
fn a_scroll_container_shows_its_cursor_and_a_node_without_input_inside_it_shows_its_own()
-> TestResult {
    let mut view = view_after_first_frame(|ui| {
        let list = Modifier::new().tag("list").height(60.dp()).padding(20.dp());
        ui.scroll(Axis::Vertical, list.cursor(Cursor::Default), |ui| {
            let label = Modifier::new().tag("label").cursor(Cursor::Text);
            ui.spacer(40.dp(), 200.dp(), label);
        });
    })?;
    let in_list_padding = near_top_left(&view, "list")?;
    assert_eq!(
        cursor_at(&mut view, in_list_padding),
        ShownCursor::Own(Cursor::Default)
    );
    assert_eq!(
        cursor_over(&mut view, "list")?,
        ShownCursor::Own(Cursor::Text)
    );
    Ok(())
}
