// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::tests::TestError;

fn edited(text: &str, anchor: usize, cursor: usize) -> Result<EditedText, TestError> {
    EditedText::of(text.to_owned(), anchor, cursor, None).ok_or(TestError::NoEditedText)
}

#[test]
fn text_around_the_cursor_is_cut_on_code_points_within_the_requested_code_units()
-> Result<(), TestError> {
    let text = edited("a🙂b雪🙂", 6, 6)?;
    assert_eq!(text.selection(), 4..4);
    assert_eq!(text.before_cursor(1), "b");
    assert_eq!(text.before_cursor(2), "b");
    assert_eq!(text.before_cursor(3), "🙂b");
    assert_eq!(text.before_cursor(40), "a🙂b");
    assert_eq!(text.after_cursor(1), "雪");
    assert_eq!(text.after_cursor(2), "雪");
    assert_eq!(text.after_cursor(3), "雪🙂");
    assert_eq!(text.selected(), None);
    Ok(())
}

#[test]
fn a_selection_is_read_in_code_units_with_the_anchor_first() -> Result<(), TestError> {
    let text = edited("a🙂b雪", 6, 1)?;
    assert_eq!(text.selection(), Range { start: 4, end: 1 });
    assert_eq!(text.selected(), Some("🙂b"));
    assert_eq!(text.before_cursor(1), "a");
    assert_eq!(text.after_cursor(1), "雪");
    assert_eq!(text.composing(), None);
    Ok(())
}

#[test]
fn surrounding_text_carries_the_selection_relative_to_its_offset() -> Result<(), TestError> {
    let text = edited("xy🙂ab雪cd", 7, 8)?;
    let surrounding = text.surrounding(3, 2);
    let expected = TextSlice {
        text: "🙂ab雪c",
        selection: 3..4,
        offset: 2,
    };
    assert_eq!(surrounding, expected);
    let whole = TextSlice {
        text: "xy🙂ab雪cd",
        selection: 5..6,
        offset: 0,
    };
    assert_eq!(text.extracted(), whole);
    let narrow = text.surrounding(1, 0);
    assert_eq!(narrow.text, "ab");
    assert_eq!((narrow.offset, narrow.selection), (4, 1..2));
    Ok(())
}

#[test]
fn the_composing_region_is_read_in_code_units() -> Result<(), TestError> {
    let composed = EditedText::of("🙂ab".to_owned(), 6, 6, Some(&(4..6)));
    let composing = composed.ok_or(TestError::NoEditedText)?.composing();
    assert_eq!(composing, Some(2..4));
    Ok(())
}
