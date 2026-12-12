// SPDX-License-Identifier: GPL-3.0-only
use super::slot_canvas_fastpath::{linear, rotating_canvas_view, sink_fill_rects, start_rotation};
use super::{Measure, WINDOW, at_ms};
use crate::animation::Animation;
use crate::geometry::{Axis, Color, Point, Rect, Size};
use crate::reactive::State;
use crate::scene::DrawCommand;
use crate::scene::test_sink::TestSink;
use crate::scroll::ScrollState;
use crate::style::INTERACTION_STYLE;
use crate::test_error::{Required, TestResult, WithoutFailures};
use crate::ui::{Modifier, TextFieldOptions, Ui};
use crate::units::{Dp, DpExt, Radians};
use crate::view::tests::slots::scroll_interactions::tooltip_style;
use crate::view::{InputEvent, SlotUpdate, View, frame_into_at, update_slots_into_at};
use std::time::Duration;

#[test]
fn empty_to_non_empty_canvas_falls_back_cleanly_with_active_rotation() -> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let width = State::new(Dp::ZERO);
    let canvas_ink = Color::rgb(0x00aa_3388);
    let mut view = rotating_canvas_view(spin.clone(), width.clone(), canvas_ink);
    let mut sink = TestSink::default();

    start_rotation(&mut view, &spin, &mut sink)?;
    sink.received.clear();
    width.set(30.dp());
    assert!(view.needs_compose());
    assert!(!view.needs_slot_update());
    assert_eq!(
        update_slots_into_at(&mut view, WINDOW, at_ms(50), &mut sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.received, []);

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(50), &mut sink).without_failures()?;
    assert!(
        sink_fill_rects(&sink, 50)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 30.dp())
    );
    Ok(())
}

#[test]
fn non_slot_motion_falls_back_cleanly_with_active_rotation() -> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let tint = Animation::new(Color::rgb(0x0022_3344))?;
    let width = State::new(12.dp());
    let canvas_ink = Color::rgb(0x00aa_3388);
    let (read_spin, read_tint, read_width) = (spin.clone(), tint.clone(), width.clone());
    let mut sink = TestSink::default();

    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (read_spin, read_tint, read_width) =
            (read_spin.clone(), read_tint.clone(), read_width.clone());
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            ui.spacer(
                40.dp(),
                20.dp(),
                Modifier::new()
                    .animated_rotation(read_spin.clone())
                    .background(Color::WHITE),
            );
            ui.spacer(
                60.dp(),
                20.dp(),
                Modifier::new().animated_background(read_tint.clone()),
            );
            let read_width = read_width.clone();
            ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                d.fill(
                    Rect::new(0.dp(), 0.dp(), read_width.get(), 20.dp()),
                    canvas_ink,
                );
            });
        });
    });

    start_rotation(&mut view, &spin, &mut sink)?;
    tint.animate_to(Color::rgb(0x0088_4422), linear(200))?;
    width.set(42.dp());
    assert!(view.needs_compose());
    assert!(!view.needs_slot_update());

    sink.received.clear();
    assert_eq!(
        update_slots_into_at(&mut view, WINDOW, at_ms(100), &mut sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.received, []);

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(100), &mut sink).without_failures()?;
    assert!(
        sink_fill_rects(&sink, 100)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 42.dp())
    );
    Ok(())
}

#[test]
fn hovered_tooltip_falls_back_cleanly_with_active_rotation() -> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let width = State::new(12.dp());
    let canvas_ink = Color::rgb(0x00aa_3388);
    let (read_spin, read_width) = (spin.clone(), width.clone());
    let mut sink = TestSink::default();

    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (read_spin, read_width) = (read_spin.clone(), read_width.clone());
        ui.provide(&INTERACTION_STYLE, tooltip_style(), move |ui| {
            let (read_spin, read_width) = (read_spin.clone(), read_width.clone());
            ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                ui.spacer(
                    40.dp(),
                    20.dp(),
                    Modifier::new()
                        .animated_rotation(read_spin.clone())
                        .tooltip("Spin info")
                        .background(Color::WHITE),
                );
                let read_width = read_width.clone();
                ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                    d.fill(
                        Rect::new(0.dp(), 0.dp(), read_width.get(), 20.dp()),
                        canvas_ink,
                    );
                });
            });
        });
    });

    start_rotation(&mut view, &spin, &mut sink)?;
    view.input(InputEvent::Move(Point::new(20.dp(), 10.dp())));
    width.set(54.dp());
    assert!(view.needs_compose());
    assert!(!view.needs_slot_update());

    sink.received.clear();
    assert_eq!(
        update_slots_into_at(&mut view, WINDOW, at_ms(50), &mut sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.received, []);

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(50), &mut sink).without_failures()?;
    let has_tooltip = sink
        .tree
        .snapshot()
        .at(Duration::from_millis(50))
        .commands()
        .iter()
        .any(|command| matches!(command, DrawCommand::Text { text, .. } if text == "Spin info"));
    assert!(has_tooltip);
    assert!(
        sink_fill_rects(&sink, 50)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 54.dp())
    );
    Ok(())
}

#[test]
fn focus_change_affecting_paint_falls_back_cleanly_without_partial_commit() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let width = State::new(12.dp());
    let canvas_ink = Color::rgb(0x0011_9966);
    let (list, read_width) = (scroll.clone(), width.clone());
    let mut sink = TestSink::default();

    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (list, read_width) = (list.clone(), read_width.clone());
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            let read_width = read_width.clone();
            ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                d.fill(
                    Rect::new(0.dp(), 0.dp(), read_width.get(), 20.dp()),
                    canvas_ink,
                );
            });
            ui.scroll(
                list.clone(),
                Modifier::new().tag("scroller").size(120.dp(), 80.dp()),
                |ui| {
                    ui.text_input(
                        "abc",
                        TextFieldOptions::default(),
                        Modifier::new().tag("field").size(120.dp(), 30.dp()),
                        |_| {},
                    );
                    ui.spacer(120.dp(), 200.dp(), Modifier::new());
                },
            );
        });
    });

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;
    let field_bounds = view.bounds_of(&"field").required("field bounds")?;
    let target = field_bounds.center();
    view.input(InputEvent::Move(target));
    view.input(InputEvent::Press(target));
    view.input(InputEvent::Release(target));
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(10), &mut sink).without_failures()?;
    let field_id = view.focus().required("focused field")?;

    sink.received.clear();
    view.input(InputEvent::Scroll {
        at: target,
        delta: Point::new(Dp::ZERO, 100.dp()),
    });
    width.set(48.dp());
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());

    assert_eq!(
        update_slots_into_at(&mut view, WINDOW, at_ms(20), &mut sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.received, []);
    assert_ne!(view.focus(), Some(field_id));
    assert!(view.needs_compose());

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(20), &mut sink).without_failures()?;
    assert!(
        sink_fill_rects(&sink, 20)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 48.dp())
    );
    Ok(())
}

#[test]
fn dirty_accessibility_metadata_falls_back_cleanly_with_active_rotation() -> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let width = State::new(12.dp());
    let disabled = State::new(false);
    let canvas_ink = Color::rgb(0x00aa_3388);
    let (read_spin, read_width, read_disabled) = (spin.clone(), width.clone(), disabled.clone());
    let mut sink = TestSink::default();

    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (read_spin, read_width, read_disabled) =
            (read_spin.clone(), read_width.clone(), read_disabled.clone());
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            let read_disabled = read_disabled.clone();
            ui.spacer(
                40.dp(),
                20.dp(),
                Modifier::new()
                    .tag("spinner")
                    .animated_rotation(read_spin.clone())
                    .semantics_dynamic(move |semantics| {
                        semantics.state.disabled = read_disabled.get();
                    })
                    .background(Color::WHITE),
            );
            let read_width = read_width.clone();
            ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                d.fill(
                    Rect::new(0.dp(), 0.dp(), read_width.get(), 20.dp()),
                    canvas_ink,
                );
            });
        });
    });

    start_rotation(&mut view, &spin, &mut sink)?;
    disabled.set(true);
    width.set(46.dp());
    assert!(view.needs_accessibility_update());
    assert!(view.needs_compose());
    assert!(!view.needs_slot_update());

    sink.received.clear();
    assert_eq!(
        update_slots_into_at(&mut view, WINDOW, at_ms(50), &mut sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.received, []);

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(50), &mut sink).without_failures()?;
    assert!(!view.needs_accessibility_update());
    assert!(
        sink_fill_rects(&sink, 50)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 46.dp())
    );
    Ok(())
}
