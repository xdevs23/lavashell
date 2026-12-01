// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_core::scene::tree::SceneTree;
use lavashell_draw::{FrameTimings, PassTiming};
use lavashell_effect_quality::{DrawId, EffectId, VariantId};

const SURFACE: SurfaceId = SurfaceId::numbered(1);

fn effect(ordinal: u64) -> TimedEffect {
    TimedEffect::Chosen(DrawTimeKey {
        draw: DrawId {
            surface: SURFACE,
            leaf: SceneTree::LEAF,
            ordinal,
            effect: EffectId(9),
        },
        variant: VariantId(1),
    })
}

fn took(label: TimingLabel, micros: u64) -> PassTiming {
    PassTiming {
        label,
        elapsed: Duration::from_micros(micros),
    }
}

const NO_EFFECT_TIMES: [(TimedEffect, Duration); 0] = [];

fn finished(frame: u64, passes: Vec<PassTiming>) -> FrameTimings {
    FrameTimings {
        frame: FrameId::numbered(frame),
        passes,
    }
}

fn drawn(frame: u64, finished: Vec<FrameTimings>) -> PassTimings {
    PassTimings {
        drawn: FrameId::numbered(frame),
        finished,
    }
}

fn drawn_and_finished(frame: u64, passes: Vec<PassTiming>) -> PassTimings {
    drawn(frame, vec![finished(frame, passes)])
}

fn timing_passes() -> GpuTiming {
    GpuTiming {
        backend: BackendPassTiming::Timed,
        ..GpuTiming::default()
    }
}

fn measuring_frames() -> GpuTiming {
    GpuTiming {
        frames: FrameTiming::Measured,
        ..timing_passes()
    }
}

fn labels_of(timing: &GpuTiming) -> Vec<TimingLabel> {
    (timing.surfaces.values())
        .flat_map(|labels| {
            (labels.frame.map(|frame| frame.label).into_iter())
                .chain(labels.effects.keys().copied())
        })
        .collect()
}

#[test]
fn frames_get_labels_only_while_frame_timing_is_measured() -> Result<(), TestError> {
    let mut timing = timing_passes();
    assert_eq!(timing.frame_label(SURFACE, 1)?, None);
    timing.frames = FrameTiming::Measured;
    assert!(timing.frame_label(SURFACE, 1)?.is_some());
    Ok(())
}

#[test]
fn nothing_is_labelled_before_the_backend_says_it_times_passes() -> Result<(), TestError> {
    let mut timing = GpuTiming {
        frames: FrameTiming::Measured,
        ..GpuTiming::default()
    };
    assert_eq!(timing.frame_label(SURFACE, 1)?, None);
    assert!(timing.label_effects(SURFACE, [effect(0)])?.is_empty());
    assert_eq!(labels_of(&timing), []);
    Ok(())
}

#[test]
fn a_surface_whose_timings_never_come_back_keeps_only_its_newest_frame_label()
-> Result<(), TestError> {
    let mut timing = measuring_frames();
    let labels: Vec<_> = (1..=3)
        .map(|sequence| timing.frame_label(SURFACE, sequence))
        .collect::<Result<Option<_>, _>>()?
        .ok_or(TestError::Unexpected("a label for each frame"))?;
    assert_eq!(labels.len(), 3);
    assert_eq!(labels_of(&timing), labels[2..]);
    Ok(())
}

#[test]
fn the_time_of_a_frame_is_kept_for_its_surface_and_its_label_goes_with_its_frame()
-> Result<(), TestError> {
    let mut timing = measuring_frames();
    let missing = || TestError::Unexpected("a label for each frame");
    let first = timing.frame_label(SURFACE, 1)?.ok_or_else(missing)?;
    assert_eq!(
        timing.record(SURFACE, &drawn(1, Vec::new())),
        NO_EFFECT_TIMES
    );
    let second = timing.frame_label(SURFACE, 2)?.ok_or_else(missing)?;
    let first_finished = drawn(2, vec![finished(1, vec![took(first, 10)])]);
    assert_eq!(timing.record(SURFACE, &first_finished), NO_EFFECT_TIMES);
    let second_finished = drawn(3, vec![finished(2, vec![took(second, 20)])]);
    assert_eq!(timing.record(SURFACE, &second_finished), NO_EFFECT_TIMES);
    let kept = GpuFrameTime {
        sequence: 2,
        elapsed: Duration::from_micros(20),
    };
    assert_eq!(timing.frame_times.get(&SURFACE), Some(&kept));
    assert_eq!(labels_of(&timing), []);
    assert!(timing.in_flight.is_empty());
    Ok(())
}

#[test]
fn an_effect_keeps_its_label_while_it_is_timed_and_loses_it_after() -> Result<(), TestError> {
    let mut timing = timing_passes();
    let first = timing.label_effects(SURFACE, [effect(0), effect(1)])?;
    let again = timing.label_effects(SURFACE, [effect(0)])?;
    assert_eq!(again.get(&effect(0)), first.get(&effect(0)));
    let gone = first.get(&effect(1)).copied();
    let timings: Vec<_> = (first.values().copied())
        .map(|label| took(label, 5))
        .collect();
    let recorded = timing.record(SURFACE, &drawn_and_finished(1, timings));
    assert_eq!(recorded, [(effect(0), Duration::from_micros(5))]);
    assert!(gone.is_some_and(|label| !labels_of(&timing).contains(&label)));
    Ok(())
}

#[test]
fn a_forgotten_surface_drops_its_labels_and_its_frame_time() -> Result<(), TestError> {
    let mut timing = measuring_frames();
    let frame = timing.frame_label(SURFACE, 1)?;
    let effects = timing.label_effects(SURFACE, [effect(0)])?;
    timing.forget_surface(SURFACE);
    let timings: Vec<_> = (frame.into_iter().chain(effects.into_values()))
        .map(|label| took(label, 5))
        .collect();
    assert_eq!(
        timing.record(SURFACE, &drawn_and_finished(1, timings)),
        NO_EFFECT_TIMES
    );
    assert_eq!(timing.frame_times.get(&SURFACE), None);
    Ok(())
}

#[test]
fn a_backend_that_cannot_time_passes_gets_no_label_for_an_effect() -> Result<(), TestError> {
    let mut timing = timing_passes();
    assert!(!timing.label_effects(SURFACE, [effect(0)])?.is_empty());
    timing.backend = BackendPassTiming::Untimed;
    assert!(timing.label_effects(SURFACE, [effect(0)])?.is_empty());
    assert_eq!(labels_of(&timing), []);
    Ok(())
}

#[test]
fn an_effect_time_counts_for_the_frame_that_drew_it_after_a_later_frame_stopped_timing_it()
-> Result<(), TestError> {
    let mut timing = timing_passes();
    let first = timing.label_effects(SURFACE, [effect(0)])?;
    assert_eq!(
        timing.record(SURFACE, &drawn(1, Vec::new())),
        NO_EFFECT_TIMES
    );
    let _second = timing.label_effects(SURFACE, [effect(1)])?;
    let timings: Vec<_> = (first.values().copied())
        .map(|label| took(label, 7))
        .collect();
    let first_finished = drawn(2, vec![finished(1, timings)]);
    assert_eq!(
        timing.record(SURFACE, &first_finished),
        [(effect(0), Duration::from_micros(7))]
    );
    Ok(())
}

#[test]
fn a_frame_time_counts_only_for_the_frame_it_was_reported_under() -> Result<(), TestError> {
    let mut timing = measuring_frames();
    let first =
        (timing.frame_label(SURFACE, 1)?).ok_or(TestError::Unexpected("a label for the frame"))?;
    assert_eq!(
        timing.record(SURFACE, &drawn(1, Vec::new())),
        NO_EFFECT_TIMES
    );
    let _second = timing.frame_label(SURFACE, 2)?;
    let reported_under_the_second = drawn(2, vec![finished(2, vec![took(first, 9)])]);
    assert_eq!(
        timing.record(SURFACE, &reported_under_the_second),
        NO_EFFECT_TIMES
    );
    assert_eq!(timing.frame_times.get(&SURFACE), None);
    Ok(())
}

#[test]
fn the_time_of_a_frame_leaves_out_the_hidden_first_draws_it_measured() -> Result<(), TestError> {
    let mut timing = measuring_frames();
    let frame =
        (timing.frame_label(SURFACE, 1)?).ok_or(TestError::Unexpected("a label for the frame"))?;
    let TimedEffect::Chosen(key) = effect(0) else {
        return Err(TestError::Unexpected("a chosen effect"));
    };
    let first_draw = TimedEffect::FirstDraw(key);
    let labels = timing.label_effects(SURFACE, [effect(0), first_draw])?;
    let label_of = |timed| {
        (labels.get(&timed).copied()).ok_or(TestError::Unexpected("a label for each timed effect"))
    };
    let timings = vec![
        took(label_of(effect(0))?, 5),
        took(label_of(first_draw)?, 8),
        took(frame, 30),
    ];
    let recorded = timing.record(SURFACE, &drawn_and_finished(1, timings));
    assert_eq!(
        recorded,
        [
            (effect(0), Duration::from_micros(5)),
            (first_draw, Duration::from_micros(8)),
        ]
    );
    let frame_without_the_first_draw = GpuFrameTime {
        sequence: 1,
        elapsed: Duration::from_micros(22),
    };
    assert_eq!(
        timing.frame_times.get(&SURFACE),
        Some(&frame_without_the_first_draw)
    );
    Ok(())
}
