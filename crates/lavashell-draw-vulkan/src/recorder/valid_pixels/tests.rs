// SPDX-License-Identifier: GPL-3.0-only
use super::{CopiedStart, ValidPixels};
use lavashell_draw::PixelRange;

fn range(columns: std::ops::Range<u32>, rows: std::ops::Range<u32>) -> PixelRange {
    PixelRange { columns, rows }
}

#[test]
fn a_copy_from_a_source_valid_over_the_whole_range_copies_it_without_a_clear() {
    let mut valid = ValidPixels::none(2);
    valid.start(0, &range(0..16, 0..16));
    let start = valid.start_from_copy(0, 1, &range(4..12, 2..6));
    let expected = CopiedStart {
        cleared: None,
        copied: Some(range(4..12, 2..6)),
    };
    assert_eq!(start, expected);
    assert_eq!(valid.of(1), Some(&range(4..12, 2..6)));
}

#[test]
fn a_copy_clears_its_range_and_copies_only_the_pixels_its_source_had_valid() {
    let mut valid = ValidPixels::none(2);
    valid.start(0, &range(0..8, 0..8));
    let start = valid.start_from_copy(0, 1, &range(4..12, 2..6));
    let expected = CopiedStart {
        cleared: Some(range(4..12, 2..6)),
        copied: Some(range(4..8, 2..6)),
    };
    assert_eq!(start, expected);
    assert_eq!(valid.of(1), Some(&range(4..12, 2..6)));
}

#[test]
fn a_copy_of_pixels_outside_the_valid_part_of_its_source_only_clears_its_range() {
    let mut valid = ValidPixels::none(2);
    valid.start(0, &range(0..8, 0..8));
    let start = valid.start_from_copy(0, 1, &range(10..12, 2..6));
    let expected = CopiedStart {
        cleared: Some(range(10..12, 2..6)),
        copied: None,
    };
    assert_eq!(start, expected);
    assert_eq!(valid.of(1), Some(&range(10..12, 2..6)));
}

#[test]
fn a_copy_from_a_source_without_valid_pixels_only_clears_its_range() {
    let mut valid = ValidPixels::none(2);
    let start = valid.start_from_copy(0, 1, &range(0..4, 0..4));
    let expected = CopiedStart {
        cleared: Some(range(0..4, 0..4)),
        copied: None,
    };
    assert_eq!(start, expected);
    assert_eq!(valid.of(1), Some(&range(0..4, 0..4)));
}
