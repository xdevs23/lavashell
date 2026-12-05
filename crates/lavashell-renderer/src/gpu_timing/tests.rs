// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_draw::{FrameTimings, PassTiming};
use lavashell_test_fixtures::issued_surface_id;
use std::time::Duration;

fn took(label: TimingLabel, micros: u64) -> PassTiming {
    PassTiming {
        label,
        elapsed: Duration::from_micros(micros),
    }
}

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
    (timing.unrecorded_frames.values())
        .map(|frame| frame.label)
        .collect()
}

#[test]
fn frames_get_labels_only_while_frame_timing_is_measured() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = timing_passes();
    assert_eq!(timing.frame_label(surface, 1)?, None);
    timing.frames = FrameTiming::Measured;
    assert!(timing.frame_label(surface, 1)?.is_some());
    Ok(())
}

#[test]
fn nothing_is_labelled_before_the_backend_says_it_times_passes() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = GpuTiming {
        frames: FrameTiming::Measured,
        ..GpuTiming::default()
    };
    assert_eq!(timing.frame_label(surface, 1)?, None);
    assert_eq!(labels_of(&timing), []);
    Ok(())
}

#[test]
fn a_surface_whose_timings_never_come_back_keeps_only_its_newest_frame_label()
-> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = measuring_frames();
    let labels: Vec<_> = (1..=3)
        .map(|sequence| timing.frame_label(surface, sequence))
        .collect::<Result<Option<_>, _>>()?
        .ok_or(TestError::Unexpected("a label for each frame"))?;
    assert_eq!(labels.len(), 3);
    assert_eq!(labels_of(&timing), labels[2..]);
    Ok(())
}

#[test]
fn the_time_of_a_frame_is_kept_for_its_surface_and_its_label_goes_with_its_frame()
-> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = measuring_frames();
    let missing = || TestError::Unexpected("a label for each frame");
    let first = timing.frame_label(surface, 1)?.ok_or_else(missing)?;
    timing.record(surface, &drawn(1, Vec::new()));
    let second = timing.frame_label(surface, 2)?.ok_or_else(missing)?;
    let first_finished = drawn(2, vec![finished(1, vec![took(first, 10)])]);
    timing.record(surface, &first_finished);
    let second_finished = drawn(3, vec![finished(2, vec![took(second, 20)])]);
    timing.record(surface, &second_finished);
    let kept = GpuFrameTime {
        sequence: 2,
        elapsed: Duration::from_micros(20),
    };
    assert_eq!(timing.frame_times.get(&surface), Some(&kept));
    assert_eq!(labels_of(&timing), []);
    assert!(timing.in_flight.is_empty());
    Ok(())
}

#[test]
fn a_forgotten_surface_drops_its_labels_and_its_frame_time() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = measuring_frames();
    let frame = timing.frame_label(surface, 1)?;
    timing.forget_surface(surface);
    let timings: Vec<_> = (frame.into_iter()).map(|label| took(label, 5)).collect();
    timing.record(surface, &drawn_and_finished(1, timings));
    assert_eq!(timing.frame_times.get(&surface), None);
    Ok(())
}

#[test]
fn a_backend_that_cannot_time_passes_gets_no_label_for_a_frame() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = measuring_frames();
    assert!(timing.frame_label(surface, 1)?.is_some());
    timing.backend = BackendPassTiming::Untimed;
    assert_eq!(timing.frame_label(surface, 2)?, None);
    assert_eq!(labels_of(&timing), []);
    Ok(())
}

#[test]
fn a_frame_time_counts_only_for_the_frame_it_was_reported_under() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let mut timing = measuring_frames();
    let first =
        (timing.frame_label(surface, 1)?).ok_or(TestError::Unexpected("a label for the frame"))?;
    timing.record(surface, &drawn(1, Vec::new()));
    let _second = timing.frame_label(surface, 2)?;
    let reported_under_the_second = drawn(2, vec![finished(2, vec![took(first, 9)])]);
    timing.record(surface, &reported_under_the_second);
    assert_eq!(timing.frame_times.get(&surface), None);
    Ok(())
}
