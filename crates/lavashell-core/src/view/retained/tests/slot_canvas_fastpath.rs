// SPDX-License-Identifier: GPL-3.0-only
use super::{Measure, WINDOW, at_ms, fill_rects, leaf_generations};
use crate::animation::{Animation, Easing, Keyframe, Keyframes, Playback, Repeat, Tween};
use crate::geometry::{Axis, Color, Insets, Point, Rect, Size};
use crate::reactive::State;
use crate::scene::tree::{ApplyError, Change, SlotChange};
use crate::scene::{Affine, ChangeSink, DrawCommand, SinkId, TextStyle};
use crate::scroll::ScrollState;
use crate::shape::Corners;
use crate::style::{BorderStyle, INTERACTION_STYLE, InteractionStyle, TooltipStyle};
use crate::test_error::{Required, TestError, TestResult, WithoutFailures};
use crate::ui::{Modifier, Ui};
use crate::units::{Dp, DpExt, NonNegativeDp, Radians, SpExt};
use crate::view::test_scene::Scene;
use crate::view::{InputEvent, SlotUpdate, View, frame_into_at, update_slots_into_at};
use std::time::Duration;

#[derive(Default)]
struct CountingSink {
    scene: Scene,
    changes: usize,
    end_frames: usize,
}

impl ChangeSink for CountingSink {
    type Error = ApplyError;

    fn id(&self) -> SinkId {
        self.scene.id()
    }

    fn change(&mut self, change: Change) -> Result<(), ApplyError> {
        self.changes += 1;
        self.scene.change(change)
    }

    fn end_frame(&mut self) -> Result<(), ApplyError> {
        self.end_frames += 1;
        self.scene.end_frame()
    }

    fn restart(&mut self) -> Result<(), ApplyError> {
        self.scene.restart()
    }
}

fn spinning_frames() -> Result<Keyframes<Radians>, TestError> {
    Ok(Keyframes::new([
        Keyframe::new(Duration::ZERO, Radians::ZERO).easing(Easing::Linear),
        Keyframe::new(Duration::from_millis(1000), Radians::TAU),
    ])?)
}

fn forever_playback() -> Playback {
    Playback {
        repeat: Repeat::Forever,
        ..Playback::default()
    }
}

fn rotated_group_transform(scene: &mut Scene, ms: u64) -> Option<Affine> {
    scene
        .at(ms)
        .groups()
        .into_iter()
        .find(|group| group.transform != Affine::IDENTITY)
        .map(|group| group.transform)
}

fn assert_rect_near(actual: Rect, expected: Rect) {
    let tol = Dp::new(1e-6);
    assert!(
        (actual.x - expected.x).abs() <= tol
            && (actual.y - expected.y).abs() <= tol
            && (actual.width - expected.width).abs() <= tol
            && (actual.height - expected.height).abs() <= tol,
        "expected {expected:?}, got {actual:?}"
    );
}

fn tooltip_style() -> InteractionStyle {
    InteractionStyle {
        tooltip: Some(TooltipStyle {
            text: TextStyle::new("sans-serif", 10.sp(), Color::WHITE),
            background: Color::TRANSPARENT,
            border: BorderStyle {
                brush: Color::WHITE.into(),
                width: NonNegativeDp::ZERO,
                radius: 4.dp(),
            },
            padding: Insets::all(4.dp()),
            gap: 6.dp(),
        }),
        ..InteractionStyle::default()
    }
}

fn rotating_canvas_view(spin: Animation<Radians>, width: State<Dp>, canvas_ink: Color) -> View {
    View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let spin = spin.clone();
        let width = width.clone();
        ui.scoped(
            "card",
            Modifier::new().size(200.dp(), 120.dp()),
            move |ui| {
                let spin = spin.clone();
                let width = width.clone();
                ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                    ui.text("Static label", Modifier::new());
                    ui.spacer(
                        40.dp(),
                        20.dp(),
                        Modifier::new()
                            .tag("spinner")
                            .animated_rotation(spin.clone())
                            .background(Color::WHITE),
                    );
                    let width = width.clone();
                    ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                        d.fill(Rect::new(0.dp(), 0.dp(), width.get(), 20.dp()), canvas_ink);
                    });
                });
            },
        );
    })
}

#[test]
fn rotating_in_slot_and_dirty_canvas_update_atomically_in_update_slots() -> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let width = State::new(12.dp());
    let canvas_ink = Color::rgb(0x0011_88cc);
    let mut view = rotating_canvas_view(spin.clone(), width.clone(), canvas_ink);
    let mut sink = CountingSink::default();

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;
    spin.play(spinning_frames()?, forever_playback());
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;

    let spinner_initial = view.bounds_of(&"spinner").required("spinner bounds")?;
    let pivot = spinner_initial.center();
    let leaves_before = leaf_generations(&sink.scene);
    let stats_before = view.stats();
    let end_frames_before = sink.end_frames;

    width.set(36.dp());
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());

    let outcome = update_slots_into_at(&mut view, WINDOW, at_ms(250), &mut sink)?;
    assert_eq!(outcome, SlotUpdate::Updated);
    assert_eq!(sink.end_frames, end_frames_before + 1);
    assert_eq!(view.stats().paints, stats_before.paints);
    assert_eq!(
        view.stats().painted_components,
        stats_before.painted_components
    );
    assert_eq!(view.stats().layouts, stats_before.layouts);

    let quarter = rotated_group_transform(&mut sink.scene, 250).required("quarter rotation")?;
    assert_eq!(quarter, Affine::rotate_about(pivot, Radians::FRAC_PI_2));
    assert_rect_near(
        view.bounds_of(&"spinner")
            .required("rotated spinner bounds")?,
        quarter.map_rect(spinner_initial),
    );
    assert!(
        fill_rects(&sink.scene)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 36.dp())
    );
    let leaves_after = leaf_generations(&sink.scene);
    assert_eq!(leaves_after[0], leaves_before[0]);
    assert!(!view.needs_frame());
    Ok(())
}

#[test]
fn rotating_in_slot_and_dirty_canvas_take_fast_path_in_frame_into_at() -> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let read_spin = spin.clone();
    let bar = Animation::new(10.dp())?;
    let read_bar = bar.clone();
    let canvas_ink = Color::rgb(0x00cc_5511);
    let mut sink = CountingSink::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let spin = read_spin.clone();
        let read_bar = read_bar.clone();
        if let Err(error) = ui.motion().bind(&read_bar) {
            ui.fail(error);
        }
        ui.scoped(
            "card",
            Modifier::new().size(200.dp(), 120.dp()),
            move |ui| {
                let spin = spin.clone();
                let read_bar = read_bar.clone();
                ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                    ui.text("Static label", Modifier::new());
                    ui.spacer(
                        40.dp(),
                        20.dp(),
                        Modifier::new()
                            .tag("spinner")
                            .animated_rotation(spin.clone())
                            .background(Color::WHITE),
                    );
                    let read_bar = read_bar.clone();
                    ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                        d.fill(
                            Rect::new(0.dp(), 0.dp(), read_bar.get(), 20.dp()),
                            canvas_ink,
                        );
                    });
                });
            },
        );
    });

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;
    spin.play(spinning_frames()?, forever_playback());
    bar.animate_to(
        50.dp(),
        Tween::new(Duration::from_millis(1000))
            .easing(Easing::Linear)
            .preserve_velocity(false),
    )?;
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;

    let spinner_initial = view.bounds_of(&"spinner").required("spinner bounds")?;
    let pivot = spinner_initial.center();
    let stats_before = view.stats();

    for (ms, expected_angle, expected_width) in [
        (250, Radians::FRAC_PI_2, 20.dp()),
        (500, Radians::PI, 30.dp()),
    ] {
        let frames_before = sink.end_frames;
        frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(ms), &mut sink).without_failures()?;
        assert_eq!(sink.end_frames, frames_before + 1, "{ms} ms");
        assert_eq!(view.stats().paints, stats_before.paints, "{ms} ms");
        assert_eq!(
            view.stats().painted_components,
            stats_before.painted_components,
            "{ms} ms"
        );
        let transform = rotated_group_transform(&mut sink.scene, ms).required("rotation")?;
        assert_eq!(transform, Affine::rotate_about(pivot, expected_angle));
        assert_rect_near(
            view.bounds_of(&"spinner").required("rotated spinner")?,
            transform.map_rect(spinner_initial),
        );
        assert!(
            fill_rects(&sink.scene)
                .iter()
                .any(|(rect, color)| *color == canvas_ink
                    && (rect.width - expected_width).abs() <= Dp::new(1e-6)),
            "{ms} ms"
        );
    }
    Ok(())
}

fn smooth_scroll_canvas_view(
    scroll: ScrollState,
    width: State<Dp>,
    canvas_ink: Color,
    revealed_ink: Color,
) -> View {
    View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (list, read_width) = (scroll.clone(), width.clone());
        let tween = Tween::new(Duration::from_millis(200)).easing(Easing::Linear);
        if let Err(error) = list.smooth(ui.motion(), tween) {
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

fn fallback_rotation_view(
    spin: Animation<Radians>,
    tint: Animation<Color>,
    width: State<Dp>,
    canvas_ink: Color,
) -> View {
    View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let (read_spin, read_tint, read_width) = (spin.clone(), tint.clone(), width.clone());
        ui.provide(&INTERACTION_STYLE, tooltip_style(), move |ui| {
            let (read_spin, read_tint, read_width) =
                (read_spin.clone(), read_tint.clone(), read_width.clone());
            ui.scoped(
                "card",
                Modifier::new().size(200.dp(), 140.dp()),
                move |ui| {
                    let (read_spin, read_tint, read_width) =
                        (read_spin.clone(), read_tint.clone(), read_width.clone());
                    ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                        ui.spacer(
                            40.dp(),
                            20.dp(),
                            Modifier::new()
                                .animated_rotation(read_spin.clone())
                                .tooltip("Spin info")
                                .background(Color::WHITE),
                        );
                        ui.spacer(
                            60.dp(),
                            20.dp(),
                            Modifier::new().animated_background(read_tint.clone()),
                        );
                        let read_width = read_width.clone();
                        ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                            let current = read_width.get();
                            if current > Dp::ZERO {
                                d.fill(Rect::new(0.dp(), 0.dp(), current, 20.dp()), canvas_ink);
                            }
                        });
                    });
                },
            );
        });
    })
}

fn assert_needs_compose_without_commit(
    view: &mut View,
    ms: u64,
    sink: &mut CountingSink,
) -> TestResult {
    let changes_before = sink.changes;
    let frames_before = sink.end_frames;
    assert_eq!(
        update_slots_into_at(view, WINDOW, at_ms(ms), sink)?,
        SlotUpdate::NeedsCompose
    );
    assert_eq!(sink.changes, changes_before);
    assert_eq!(sink.end_frames, frames_before);
    Ok(())
}

#[test]
fn scroll_follower_and_dirty_canvas_update_atomically_and_fallback_past_culling_margin()
-> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let width = State::new(16.dp());
    let canvas_ink = Color::rgb(0x0022_aa66);
    let revealed_ink = Color::rgb(0x00ee_2255);
    let mut sink = CountingSink::default();
    let mut view =
        smooth_scroll_canvas_view(scroll.clone(), width.clone(), canvas_ink, revealed_ink);

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;
    assert!(
        !fill_rects(&sink.scene)
            .iter()
            .any(|(_, color)| *color == revealed_ink)
    );

    let stats_before = view.stats();
    let end_frames_before = sink.end_frames;
    scroll.scroll_by(20.dp());
    width.set(32.dp());
    assert!(!view.needs_compose());
    assert!(view.needs_slot_update());

    let outcome = update_slots_into_at(&mut view, WINDOW, at_ms(16), &mut sink)?;
    assert_eq!(outcome, SlotUpdate::Updated);
    assert_eq!(sink.end_frames, end_frames_before + 1);
    assert_eq!(view.stats().paints, stats_before.paints);
    assert_eq!(
        view.stats().painted_components,
        stats_before.painted_components
    );
    let has_slot_motion = sink.scene.changes().iter().any(|change| {
        matches!(
            change,
            Change::SetSlot {
                slot: SlotChange::Transform(slot),
                ..
            } if slot.moves()
        )
    });
    let has_canvas_change = sink
        .scene
        .changes()
        .iter()
        .any(|change| matches!(change, Change::SetContent { .. }));
    assert!(has_slot_motion);
    assert!(has_canvas_change);
    assert!(
        fill_rects(&sink.scene)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 32.dp())
    );

    scroll.scroll_by(480.dp());
    width.set(44.dp());
    assert!(view.needs_compose());
    assert_needs_compose_without_commit(&mut view, 32, &mut sink)?;

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(240), &mut sink).without_failures()?;
    assert_eq!(view.stats().paints, stats_before.paints + 1);
    assert!(
        fill_rects(&sink.scene)
            .iter()
            .any(|(_, color)| *color == revealed_ink)
    );
    Ok(())
}

#[test]
fn non_slot_motion_tooltip_and_empty_to_non_empty_canvas_fallback_cleanly_with_rotation()
-> TestResult {
    let spin = Animation::new(Radians::ZERO)?;
    let tint = Animation::new(Color::rgb(0x0022_3344))?;
    let width = State::new(Dp::ZERO);
    let canvas_ink = Color::rgb(0x00aa_3388);
    let mut sink = CountingSink::default();
    let mut view = fallback_rotation_view(spin.clone(), tint.clone(), width.clone(), canvas_ink);

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;
    spin.play(spinning_frames()?, forever_playback());
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(0), &mut sink).without_failures()?;

    width.set(30.dp());
    assert_needs_compose_without_commit(&mut view, 50, &mut sink)?;
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(50), &mut sink).without_failures()?;
    assert!(
        fill_rects(&sink.scene)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 30.dp())
    );

    let updated_tint = Color::rgb(0x0088_4422);
    tint.animate_to(
        updated_tint,
        Tween::new(Duration::from_millis(200)).easing(Easing::Linear),
    )?;
    width.set(42.dp());
    assert_needs_compose_without_commit(&mut view, 150, &mut sink)?;
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(150), &mut sink).without_failures()?;
    assert!(
        fill_rects(&sink.scene)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 42.dp())
    );

    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(300), &mut sink).without_failures()?;
    view.input(InputEvent::Move(Point::new(20.dp(), 10.dp())));
    width.set(54.dp());
    assert_needs_compose_without_commit(&mut view, 350, &mut sink)?;
    frame_into_at(&mut view, WINDOW, &mut Measure, at_ms(350), &mut sink).without_failures()?;
    let has_tooltip =
        sink.scene.commands().iter().any(
            |command| matches!(command, DrawCommand::Text { text, .. } if text == "Spin info"),
        );
    assert!(has_tooltip);
    assert!(
        fill_rects(&sink.scene)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 54.dp())
    );
    Ok(())
}
