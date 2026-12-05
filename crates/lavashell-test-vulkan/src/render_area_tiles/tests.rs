// SPDX-License-Identifier: GPL-3.0-only
use super::common_multiple;

#[test]
fn a_reported_granularity_is_combined_with_the_tile_into_their_least_common_multiple() {
    for (reported, tile, combined) in [
        (1, 32, 32),
        (32, 32, 32),
        (64, 16, 64),
        (24, 32, 96),
        (12, 16, 48),
        (7, 32, 224),
        (5, 16, 80),
    ] {
        assert_eq!(common_multiple(reported, tile), combined);
    }
}

#[test]
fn a_granularity_without_a_common_multiple_within_32_bits_is_reported_as_zero() {
    assert_eq!(common_multiple(65_537, 65_539), 0);
}

#[test]
fn a_reported_granularity_of_zero_stays_zero() {
    assert_eq!(common_multiple(0, 32), 0);
}
