// SPDX-License-Identifier: GPL-3.0-only
use super::{assert_f64_eq, assert_f64s_eq, require_closing_with_step};
use crate::test_error::{Required, TestError, TestResult};

#[test]
fn a_gap_that_shrinks_with_the_square_of_the_step_closes_at_order_two() -> TestResult {
    require_closing_with_step(2.0, |step| Ok(step.as_secs_f64().powi(2)))
}

#[test]
fn a_gap_that_stays_the_same_fails_with_the_gaps_it_saw() -> TestResult {
    let failure = require_closing_with_step(2.0, |_step| Ok(0.5))
        .err()
        .required("a failure for a gap that stays the same")?;
    let TestError::GapStaysOpen { order, gaps } = failure else {
        return Err(failure);
    };
    assert_f64_eq(order, 2.0);
    assert_f64s_eq(&gaps, &[0.5, 0.5, 0.5]);
    Ok(())
}
