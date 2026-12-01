// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn surrounding(text: &str, cursor: usize, anchor: usize) -> Result<SurroundingText, OffBoundary> {
    SurroundingText::new(text.into(), cursor, anchor)
}

fn parts(text: &SurroundingText) -> (&str, usize, usize) {
    (text.text(), text.cursor(), text.anchor())
}

#[test]
fn a_cursor_or_an_anchor_inside_a_character_is_refused() {
    assert_eq!(surrounding("a雪", 2, 1), Err(OffBoundary));
    assert_eq!(surrounding("a雪", 1, 3), Err(OffBoundary));
    assert_eq!(surrounding("a雪", 5, 5), Err(OffBoundary));
    assert!(surrounding("a雪", 4, 1).is_ok());
}

#[test]
fn a_clamped_cursor_and_anchor_move_back_to_a_character_boundary_inside_the_text() {
    let clamped = SurroundingText::clamped("a雪".into(), 3, 9);
    assert_eq!(parts(&clamped), ("a雪", 1, 4));
}

#[test]
fn the_selection_runs_from_the_earlier_to_the_later_of_cursor_and_anchor() -> Result<(), OffBoundary>
{
    let backwards = surrounding("hello world", 2, 7)?;
    assert_eq!(backwards.selection(), 2..7);
    assert_eq!(backwards.before_selection(), "he");
    let forwards = surrounding("hello world", 7, 2)?;
    assert_eq!(forwards.selection(), 2..7);
    assert_eq!(SurroundingText::at_end("hi").selection(), 2..2);
    Ok(())
}

#[test]
fn a_text_within_the_limit_is_kept_whole() -> Result<(), OffBoundary> {
    let text = surrounding("hello", 1, 3)?;
    assert_eq!(text.within(5), text);
    Ok(())
}

#[test]
fn a_long_text_keeps_the_selection_with_as_much_on_each_side_as_fits() -> Result<(), OffBoundary> {
    let text = surrounding("0123456789", 5, 6)?;
    assert_eq!(parts(&text.within(5)), ("34567", 2, 3));
    let near_end = surrounding("0123456789", 9, 9)?;
    assert_eq!(parts(&near_end.within(4)), ("6789", 3, 3));
    let near_start = surrounding("0123456789", 0, 1)?;
    assert_eq!(parts(&near_start.within(4)), ("0123", 0, 1));
    Ok(())
}

#[test]
fn a_long_text_is_cut_only_at_character_boundaries() -> Result<(), OffBoundary> {
    let text = surrounding("雪雪雪雪", 6, 6)?;
    let within = text.within(7);
    assert!(within.text().len() <= 7);
    assert_eq!(parts(&within), ("雪雪", 3, 3));
    Ok(())
}

#[test]
fn a_selection_longer_than_the_limit_keeps_the_text_around_the_cursor() -> Result<(), OffBoundary> {
    let text = surrounding("0123456789", 8, 1)?;
    assert_eq!(parts(&text.within(4)), ("6789", 2, 0));
    Ok(())
}

#[cfg(feature = "serde")]
#[test]
fn a_read_text_keeps_its_offsets_and_offsets_inside_a_character_are_not_read()
-> crate::test_error::TestResult {
    let text = surrounding("a雪", 4, 1)?;
    let bytes = postcard::to_allocvec(&text)?;
    assert_eq!(postcard::from_bytes::<SurroundingText>(&bytes)?, text);
    let off_boundary = postcard::to_allocvec(&("a雪", 2_usize, 1_usize))?;
    assert!(postcard::from_bytes::<SurroundingText>(&off_boundary).is_err());
    Ok(())
}

#[test]
fn a_limit_shorter_than_a_character_keeps_only_whole_characters() -> Result<(), OffBoundary> {
    for limit in 0..4 {
        for offset in [0, 4, 8] {
            let within = surrounding("😀😀", offset, offset)?.within(limit);
            assert_eq!(parts(&within), ("", 0, 0));
        }
        let selected = surrounding("😀😀", 8, 0)?.within(limit);
        assert_eq!(parts(&selected), ("", 0, 0));
    }
    let after_one_byte = surrounding("a😀b", 1, 1)?.within(3);
    assert_eq!(parts(&after_one_byte), ("a", 1, 1));
    let before_one_byte = surrounding("a😀b", 5, 5)?.within(3);
    assert_eq!(parts(&before_one_byte), ("b", 0, 0));
    Ok(())
}
