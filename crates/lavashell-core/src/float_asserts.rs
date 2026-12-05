// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use std::time::Duration;

pub(crate) fn same_f64(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= f64::EPSILON * expected.abs().max(f64::MIN_POSITIVE)
}

#[track_caller]
pub(crate) fn assert_f64_eq(actual: f64, expected: f64) {
    assert!(
        same_f64(actual, expected),
        "{actual} differs from {expected}"
    );
}

#[track_caller]
pub(crate) fn assert_f64_within(actual: f64, expected: f64, rounding: f64) {
    assert!(
        (actual - expected).abs() <= rounding,
        "{actual} differs from {expected} by more than {rounding}"
    );
}

#[track_caller]
pub(crate) fn assert_f64s_eq(actual: &[f64], expected: &[f64]) {
    assert!(
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| same_f64(*actual, *expected)),
        "{actual:?} differs from {expected:?}"
    );
}

const STEPS: [Duration; 3] = [
    Duration::from_millis(10),
    Duration::from_millis(1),
    Duration::from_micros(100),
];

pub(crate) fn require_closing_with_step(
    order: f64,
    gap: impl FnMut(Duration) -> Result<f64, TestError>,
) -> Result<(), TestError> {
    let gaps = STEPS.into_iter().map(gap).collect::<Result<Vec<_>, _>>()?;
    let closes = STEPS.windows(2).zip(gaps.windows(2)).all(|(steps, gaps)| {
        gaps[1] <= gaps[0] * steps[1].div_duration_f64(steps[0]).powf(order / 2.0)
    });
    if closes {
        Ok(())
    } else {
        Err(TestError::GapStaysOpen { order, gaps })
    }
}

#[cfg(test)]
mod tests;
