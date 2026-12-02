// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn rounds_fractions_up() {
    assert_eq!(whole_number_at_or_above(2.25), Some(3));
}

#[test]
fn keeps_whole_numbers() {
    assert_eq!(whole_number_at_or_above(7.0), Some(7));
}

#[test]
fn lifts_values_below_zero_to_zero() {
    assert_eq!(whole_number_at_or_above(-4.5), Some(0));
}

#[test]
fn reaches_the_largest_whole_number() {
    assert_eq!(
        whole_number_at_or_above(f64::from(u32::MAX) - 0.5),
        Some(u32::MAX)
    );
}

#[test]
fn rejects_values_past_the_largest_whole_number() {
    assert_eq!(whole_number_at_or_above(f64::from(u32::MAX) + 0.5), None);
}

#[test]
fn rejects_values_that_are_not_numbers() {
    assert_eq!(whole_number_at_or_above(f64::NAN), None);
}
