// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const MIXED: &str = "a🙂b雪";

#[test]
fn the_length_and_offsets_count_a_surrogate_pair_as_two_code_units() {
    assert_eq!(utf16_length(MIXED), Some(5));
    assert_eq!(utf16_length(""), Some(0));
    assert_eq!(utf16_range(MIXED, 5, 1), Some(Range { start: 3, end: 1 }));
    assert_eq!(utf16_range(MIXED, 9, 9), Some(5..5));
}

#[test]
fn walking_stops_before_a_partly_reached_pair_or_covers_it_whole() {
    let excluded = |from, units| walk_forward(MIXED, from, units, PartialCharacter::Excluded);
    assert_eq!(excluded(0, 2), Walked { byte: 1, units: 1 });
    assert_eq!(excluded(0, 3), Walked { byte: 5, units: 3 });
    assert_eq!(excluded(1, 40), Walked { byte: 9, units: 4 });
    assert_eq!(forward(MIXED, 0, 2, PartialCharacter::Covered), 5);
    assert_eq!(backward(MIXED, 6, 2, PartialCharacter::Excluded), 5);
    assert_eq!(backward(MIXED, 6, 2, PartialCharacter::Covered), 1);
    assert_eq!(
        walk_backward(MIXED, 9, 40, PartialCharacter::Excluded),
        Walked { byte: 0, units: 5 }
    );
    assert_eq!(forward(MIXED, 6, 0, PartialCharacter::Covered), 6);
}

#[test]
fn an_offset_inside_a_pair_rounds_down_and_an_offset_past_the_text_has_no_byte() {
    assert_eq!(byte_at(MIXED, 0), Some(0));
    assert_eq!(byte_at(MIXED, 2), Some(1));
    assert_eq!(byte_at(MIXED, 3), Some(5));
    assert_eq!(byte_at(MIXED, 5), Some(9));
    assert_eq!(byte_at(MIXED, 6), None);
    assert_eq!(byte_at("🙂", 1), Some(0));
    assert_eq!(clamped_byte_at(MIXED, 6), 9);
    assert_eq!(clamped_byte_at(MIXED, u32::MAX), 9);
}

#[test]
fn code_points_move_over_whole_characters_and_stop_at_the_ends() {
    assert_eq!(forward_code_points(MIXED, 0, 2), 5);
    assert_eq!(forward_code_points(MIXED, 5, 1), 6);
    assert_eq!(forward_code_points(MIXED, 5, 9), 9);
    assert_eq!(backward_code_points(MIXED, 9, 2), 5);
    assert_eq!(backward_code_points(MIXED, 9, 3), 1);
    assert_eq!(backward_code_points(MIXED, 5, 0), 5);
    assert_eq!(backward_code_points(MIXED, 5, 9), 0);
}
