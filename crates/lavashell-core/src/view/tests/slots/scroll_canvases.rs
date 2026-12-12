// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::scene::Brush;
use crate::scene::test_sink::{Received, TestSink, TestSinkError};
use crate::ui::Ui;

const AREA: Viewport = Viewport::new(WINDOW_SIZE, Density::ONE);

fn at_ms(ms: u64) -> FrameTime {
    let time = Duration::from_millis(ms);
    FrameTime {
        now: time,
        presentation: time,
        ..FrameTime::default()
    }
}

fn fill_rects(sink: &TestSink, ms: u64) -> Vec<(Rect, Color)> {
    sink.tree
        .snapshot()
        .at(Duration::from_millis(ms))
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            DrawCommand::Fill {
                shape,
                brush: Brush::Solid(color),
            } => Some((shape.bounds(), color)),
            _ => None,
        })
        .collect()
}

fn smooth_scroll_canvas_view(
    scroll: ScrollState,
    width: State<Dp>,
    canvas_ink: Color,
    revealed_ink: Color,
) -> View {
    View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (list, read_width) = (scroll.clone(), width.clone());
        if let Err(error) = list.smooth(ui.motion(), linear(200)) {
            ui.fail(error);
        }
        let modifier = Modifier::new()
            .size(120.dp(), 100.dp())
            .clip(Corners::default());
        ui.scroll(list, modifier, move |ui| {
            let read_width = read_width.clone();
            ui.scoped(
                "top_canvas",
                Modifier::new().size(120.dp(), 40.dp()),
                move |ui| {
                    let read_width = read_width.clone();
                    ui.canvas(Size::new(100.dp(), 40.dp()), Modifier::new(), move |d| {
                        d.fill(
                            Rect::new(0.dp(), 0.dp(), read_width.get(), 40.dp()),
                            canvas_ink,
                        );
                    });
                },
            );
            for row in 0..20_u32 {
                let color = if row == 12 {
                    revealed_ink
                } else {
                    Color::rgb(row + 1)
                };
                ui.spacer(120.dp(), 40.dp(), Modifier::new().background(color));
            }
        });
    })
}

#[test]
fn scroll_follower_and_dirty_canvas_update_atomically_and_fallback_past_culling_margin()
-> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let width = State::new(16.dp());
    let canvas_ink = Color::rgb(0x0022_aa66);
    let revealed_ink = Color::rgb(0x00ee_2255);
    let mut sink = TestSink::default();
    let mut view =
        smooth_scroll_canvas_view(scroll.clone(), width.clone(), canvas_ink, revealed_ink);

    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(0), &mut sink).without_failures()?;
    assert!(
        !fill_rects(&sink, 0)
            .iter()
            .any(|(_, color)| *color == revealed_ink)
    );

    let stats_before = view.stats();
    sink.received.clear();
    scroll.scroll_by(20.dp());
    width.set(32.dp());
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());

    let outcome = update_slots_into_at(&mut view, AREA, at_ms(16), &mut sink)?;
    assert_eq!(outcome, SlotUpdate::Updated);
    assert_eq!(
        sink.received,
        [Received::SetSlot, Received::SetContent, Received::End]
    );
    assert_eq!(view.stats().paints, stats_before.paints);
    assert_eq!(
        view.stats().painted_components,
        stats_before.painted_components
    );
    assert!(
        fill_rects(&sink, 16)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 32.dp())
    );

    sink.received.clear();
    scroll.scroll_by(480.dp());
    width.set(44.dp());
    assert!(view.needs_compose());
    assert_eq!(
        update_slots_into_at(&mut view, AREA, at_ms(32), &mut sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.received, []);

    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(240), &mut sink).without_failures()?;
    assert_eq!(view.stats().paints, stats_before.paints + 1);
    assert!(
        fill_rects(&sink, 240)
            .iter()
            .any(|(_, color)| *color == revealed_ink)
    );
    Ok(())
}

#[test]
fn scroll_only_slot_update_succeeds_with_unrelated_shared_element_and_departure() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let moved = State::new(false);
    let present = State::new(true);
    let (list, read_moved, read_present) = (scroll.clone(), moved.clone(), present.clone());
    let mut sink = TestSink::default();

    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (list, read_moved, read_present) =
            (list.clone(), read_moved.clone(), read_present.clone());
        let tween = linear(400);
        ui.layout(Axis::Horizontal, Modifier::new(), move |ui| {
            ui.scroll(
                list.clone(),
                Modifier::new().size(80.dp(), 100.dp()),
                |ui| {
                    ui.spacer(80.dp(), 240.dp(), Modifier::new().background(Color::WHITE));
                },
            );
            let shifted = read_moved.get();
            ui.layout(
                Axis::Vertical,
                Modifier::new().size(80.dp(), 100.dp()),
                move |ui| {
                    if !shifted {
                        ui.shared("badge", Modifier::new().transition(tween), |ui| {
                            ui.spacer(
                                20.dp(),
                                20.dp(),
                                Modifier::new().background(Color::rgb(0x0011_2233)),
                            );
                        });
                    }
                    if shifted {
                        ui.spacer(20.dp(), 30.dp(), Modifier::new());
                        ui.shared("badge", Modifier::new().transition(tween), |ui| {
                            ui.spacer(
                                20.dp(),
                                20.dp(),
                                Modifier::new().background(Color::rgb(0x0011_2233)),
                            );
                        });
                    }
                    if read_present.get() {
                        ui.spacer(
                            20.dp(),
                            20.dp(),
                            Modifier::new()
                                .background(Color::rgb(0x0033_2211))
                                .transition(Transition::new(tween).exit(
                                    Presence::default().opacity(crate::constant!(
                                        crate::units::Fraction::try_new(0.0)
                                    )),
                                )),
                        );
                    }
                },
            );
        });
    });

    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(0), &mut sink).without_failures()?;
    moved.set(true);
    present.set(false);
    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(50), &mut sink).without_failures()?;
    assert!(!view.painting.shared.is_empty());
    assert!(view.transitions.has_departures());

    let stats_before = view.stats();
    sink.received.clear();
    view.input(InputEvent::Scroll {
        at: Point::new(40.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, 30.dp()),
    });
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());
    assert_eq!(
        update_slots_into_at(&mut view, AREA, at_ms(66), &mut sink)?,
        SlotUpdate::Updated
    );
    assert_eq!(sink.received, [Received::SetSlot, Received::End]);
    assert_eq!(view.stats().paints, stats_before.paints);
    assert_eq!(scroll.offset(), 30.dp());
    Ok(())
}

#[test]
fn resting_smooth_scroll_updates_via_slots_on_jump_to_and_animation_controls() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut sink = TestSink::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let list = list.clone();
        if let Err(error) = list.smooth(ui.motion(), linear(200)) {
            ui.fail(error);
        }
        ui.scroll(list, Modifier::new().size(100.dp(), 100.dp()), |ui| {
            ui.spacer(100.dp(), 300.dp(), Modifier::new().background(Color::WHITE));
        });
    });

    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(0), &mut sink).without_failures()?;
    let stats_before = view.stats();

    sink.received.clear();
    scroll.jump_to(40.dp());
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());
    assert_eq!(
        update_slots_into_at(&mut view, AREA, at_ms(16), &mut sink)?,
        SlotUpdate::Updated
    );
    assert_eq!(sink.received, [Received::SetSlot, Received::End]);
    assert_eq!(scroll.offset(), 40.dp());

    sink.received.clear();
    scroll.scroll_by(100.dp());
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());
    assert_eq!(
        update_slots_into_at(&mut view, AREA, at_ms(16), &mut sink)?,
        SlotUpdate::Updated
    );
    assert_eq!(sink.received, [Received::SetSlot, Received::End]);

    let animation = scroll
        .moving_animation()
        .required("bound smooth scroll animation")?;
    sink.received.clear();
    animation.pause();
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());
    assert_eq!(
        update_slots_into_at(&mut view, AREA, at_ms(66), &mut sink)?,
        SlotUpdate::Updated
    );
    assert_eq!(sink.received, [Received::SetSlot, Received::End]);

    sink.received.clear();
    animation.seek(Duration::from_millis(100));
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());
    assert_eq!(
        update_slots_into_at(&mut view, AREA, at_ms(66), &mut sink)?,
        SlotUpdate::Updated
    );
    assert_eq!(sink.received, [Received::SetSlot, Received::End]);
    assert_eq!(view.stats().paints, stats_before.paints);
    assert_eq!(scroll.offset(), 90.dp());
    Ok(())
}

#[test]
fn sink_failure_mid_slot_and_canvas_commit_recovers_cleanly_on_next_frame() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let width = State::new(16.dp());
    let canvas_ink = Color::rgb(0x0022_aa66);
    let revealed_ink = Color::rgb(0x00ee_2255);
    let mut sink = TestSink::default();
    let mut view =
        smooth_scroll_canvas_view(scroll.clone(), width.clone(), canvas_ink, revealed_ink);

    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(0), &mut sink).without_failures()?;

    sink.received.clear();
    sink.failing.extend([1]);
    scroll.scroll_by(20.dp());
    width.set(36.dp());

    let failed = update_slots_into_at(&mut view, AREA, at_ms(16), &mut sink);
    assert_eq!(
        failed,
        Err(FrameError::Sink(TestSinkError::Planned(
            Received::SetContent
        )))
    );
    assert_eq!(
        sink.received,
        [Received::SetSlot, Received::SetContent, Received::Restart]
    );
    assert!(view.needs_compose());

    sink.received.clear();
    frame_into_at(&mut view, AREA, &mut Metrics, at_ms(16), &mut sink).without_failures()?;
    assert!(sink.received.ends_with(&[Received::End]));
    assert!(
        fill_rects(&sink, 16)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 36.dp())
    );
    Ok(())
}
