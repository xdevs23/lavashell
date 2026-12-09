// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const MILLISECOND: Duration = Duration::from_millis(1);

fn record_frames(cadence: &mut FrameCadence, timestamps: &[f64]) {
    for &timestamp in timestamps {
        if let Some(at) = DomTimestamp(timestamp).duration() {
            cadence.record(at, FrameSequence::FollowsPrevious);
        }
    }
}

#[test]
fn a_dom_timestamp_counts_milliseconds_since_the_time_origin() {
    assert_eq!(
        DomTimestamp(1500.0).duration(),
        Some(Duration::from_millis(1500))
    );
    assert_eq!(
        DomTimestamp(0.25).duration(),
        Some(Duration::from_micros(250))
    );
    assert_eq!(
        DomTimestamp(16.0).input_time(),
        Some(InputTime(Duration::from_millis(16)))
    );
}

#[test]
fn a_negative_or_unbounded_dom_timestamp_has_no_duration() {
    for timestamp in [-1.0, f64::NAN, f64::INFINITY, f64::MAX] {
        assert_eq!(DomTimestamp(timestamp).duration(), None, "{timestamp}");
    }
}

#[test]
fn the_refresh_interval_follows_the_frames_without_a_rate_known_in_advance() {
    let nanosecond_rounding_of_two_timestamps = Duration::from_nanos(2);
    for interval in [16.0, 8.0, 6.944, 4.0, 33.333] {
        let mut cadence = FrameCadence::default();
        let timestamps: Vec<f64> = (0..10).map(|frame| f64::from(frame) * interval).collect();
        record_frames(&mut cadence, &timestamps);
        let expected = MILLISECOND.mul_f64(interval);
        let refresh = cadence.refresh();
        assert!(
            refresh.is_some_and(
                |refresh| refresh.abs_diff(expected) <= nanosecond_rounding_of_two_timestamps
            ),
            "{interval}: {refresh:?}"
        );
    }
}

#[test]
fn a_dropped_frame_counts_as_the_refreshes_it_spans() {
    let mut cadence = FrameCadence::default();
    record_frames(&mut cadence, &[0.0, 10.0, 20.0, 40.0, 50.0, 80.0]);
    assert_eq!(cadence.refresh(), Some(10 * MILLISECOND));
}

#[test]
fn jittered_frames_average_into_the_refresh_interval() {
    let mut cadence = FrameCadence::default();
    record_frames(&mut cadence, &[0.0, 10.0, 19.0, 30.0, 40.0, 49.0, 60.0]);
    assert_eq!(cadence.refresh(), Some(10 * MILLISECOND));
}

fn record_intervals(cadence: &mut FrameCadence, intervals: &[f64]) -> Vec<Option<Duration>> {
    let mut at = cadence.last.unwrap_or_else(|| {
        cadence.record(Duration::ZERO, FrameSequence::StartsAfterPause);
        Duration::ZERO
    });
    intervals
        .iter()
        .map(|&interval| {
            at += MILLISECOND.mul_f64(interval);
            cadence.record(at, FrameSequence::FollowsPrevious);
            cadence.refresh()
        })
        .collect()
}

fn refresh_of(millis: f64) -> Duration {
    MILLISECOND.mul_f64(millis)
}

#[test]
fn moving_to_a_slower_display_reports_its_refresh_once_most_recent_frames_follow_it() {
    let mut cadence = FrameCadence::default();
    let faster = [8.333; MEASURED_INTERVALS];
    assert_eq!(
        record_intervals(&mut cadence, &faster).last(),
        Some(&Some(refresh_of(8.333)))
    );
    let slower = [16.667; MEASURED_INTERVALS];
    let estimates = record_intervals(&mut cadence, &slower);
    let outvoted = MEASURED_INTERVALS / 2;
    assert_eq!(
        estimates[..outvoted],
        [Some(refresh_of(8.333)); MEASURED_INTERVALS / 2]
    );
    assert!(
        (estimates[outvoted..].iter()).all(|estimate| *estimate == Some(refresh_of(16.667))),
        "{estimates:?}"
    );
}

#[test]
fn moving_to_a_faster_display_reports_its_refresh_once_most_recent_frames_follow_it() {
    let mut cadence = FrameCadence::default();
    assert_eq!(
        record_intervals(&mut cadence, &[16.0; MEASURED_INTERVALS]).last(),
        Some(&Some(refresh_of(16.0)))
    );
    let estimates = record_intervals(&mut cadence, &[8.0; MEASURED_INTERVALS]);
    let outvoted = MEASURED_INTERVALS / 2;
    assert_eq!(estimates[outvoted - 1], Some(refresh_of(16.0)));
    assert_eq!(estimates[outvoted], Some(refresh_of(8.0)));
}

#[test]
fn a_single_short_frame_between_regular_frames_leaves_the_refresh_unchanged() {
    let mut cadence = FrameCadence::default();
    assert_eq!(
        record_intervals(&mut cadence, &[16.7, 8.3, 16.7]),
        [None, None, Some(refresh_of(16.7))]
    );
    let settled = record_intervals(&mut cadence, &[16.7; MEASURED_INTERVALS]);
    let glitched = record_intervals(&mut cadence, &[8.3, 16.7, 16.7]);
    assert!(
        (settled.iter().chain(&glitched)).all(|estimate| *estimate == Some(refresh_of(16.7))),
        "{settled:?} {glitched:?}"
    );
}

#[test]
fn a_single_long_frame_among_the_first_intervals_leaves_the_refresh_unchanged() {
    let mut cadence = FrameCadence::default();
    assert_eq!(
        record_intervals(&mut cadence, &[10.0, 20.0, 10.0, 10.0]),
        [None, None, Some(refresh_of(10.0)), Some(refresh_of(10.0))]
    );
}

#[test]
fn a_forgotten_refresh_is_measured_again_from_the_next_frames() {
    let mut cadence = FrameCadence::default();
    record_frames(&mut cadence, &[0.0, 8.0, 16.0, 24.0]);
    cadence.forget_refresh();
    assert_eq!(cadence.refresh(), None);
    record_frames(&mut cadence, &[44.0, 64.0]);
    assert_eq!(cadence.refresh(), None);
    record_frames(&mut cadence, &[84.0]);
    assert_eq!(cadence.refresh(), Some(20 * MILLISECOND));
}

#[test]
fn a_frame_after_a_pause_measures_no_interval() {
    let mut cadence = FrameCadence::default();
    record_frames(&mut cadence, &[0.0, 10.0]);
    cadence.record(Duration::from_millis(500), FrameSequence::StartsAfterPause);
    record_frames(&mut cadence, &[510.0]);
    assert_eq!(cadence.refresh(), None);
    record_frames(&mut cadence, &[520.0]);
    assert_eq!(cadence.refresh(), Some(10 * MILLISECOND));
}

#[test]
fn an_earlier_timestamp_is_clamped_to_the_last_frame_and_measures_no_interval() {
    let mut cadence = FrameCadence::default();
    record_frames(&mut cadence, &[100.0, 110.0, 90.0, 120.0]);
    assert_eq!(cadence.refresh(), None);
    record_frames(&mut cadence, &[130.0]);
    assert_eq!(cadence.refresh(), Some(10 * MILLISECOND));
}

#[test]
fn no_refresh_is_known_before_enough_intervals_outvote_one_outlier() {
    let mut cadence = FrameCadence::default();
    assert_eq!(cadence.refresh(), None);
    record_frames(&mut cadence, &[5.0, 15.0, 25.0]);
    assert_eq!(cadence.refresh(), None);
    record_frames(&mut cadence, &[35.0]);
    assert_eq!(cadence.refresh(), Some(10 * MILLISECOND));
}
