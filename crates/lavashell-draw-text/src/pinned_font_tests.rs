// SPDX-License-Identifier: GPL-3.0-only
use crate::tests::{
    TestError, attributes, clusters_in, face_named_by, left_edge, paragraph_style, plain,
    right_edge, same_but_for_rounding_of_sums, texts_of,
};
use crate::{
    Caret, Cluster, Direction, HorizontalAlignment, Line, Paragraph, ParagraphStyle, TextAttributes,
};
use lavashell_draw_fonts::{FontSet, SystemFonts};
use std::ops::Range;

const PINNED_FAMILIES: [(&str, &str); 3] = [
    ("latin", "LAVASHELL_TEST_FONT"),
    ("hebrew", "LAVASHELL_TEST_HEBREW_FONT"),
    ("emoji", "LAVASHELL_TEST_EMOJI_FONT"),
];

pub(crate) fn pinned_fonts() -> Result<FontSet, TestError> {
    let families = (PINNED_FAMILIES.iter())
        .map(|&(family, variable)| Ok((family.to_owned(), vec![face_named_by(variable)?])))
        .collect::<Result<_, TestError>>()?;
    Ok(FontSet::new(families, SystemFonts::default()))
}

pub(crate) fn pinned(size: f64) -> Result<TextAttributes, TestError> {
    Ok(TextAttributes {
        families: PINNED_FAMILIES.map(|(family, _)| family.to_owned()).into(),
        ..attributes("latin", size)?
    })
}

#[test]
fn a_right_to_left_paragraph_runs_from_the_edge_it_is_aligned_to() -> Result<(), TestError> {
    let fonts = pinned_fonts()?;
    let text = "אבג 123";
    let width = 296.0;
    let aligned = |alignment| -> Result<Paragraph, TestError> {
        let style = ParagraphStyle {
            alignment,
            direction: Direction::RightToLeft,
            ..paragraph_style(Some(width))?
        };
        plain(&fonts, text, pinned(16.0)?, &style)
    };
    let right = aligned(HorizontalAlignment::Right)?;
    let left = aligned(HorizontalAlignment::Left)?;
    assert!(same_but_for_rounding_of_sums(
        right_edge(right.clusters()),
        width
    ));
    assert!(same_but_for_rounding_of_sums(
        left_edge(left.clusters()),
        0.0
    ));
    let hebrew = clusters_in(&right, text, "א");
    let digits = clusters_in(&right, text, "1");
    assert!(
        hebrew.first().map(|cluster| cluster.left().get())
            > digits.first().map(|cluster| cluster.left().get())
    );
    assert!(
        hebrew
            .iter()
            .all(|cluster| cluster.direction() == Direction::RightToLeft)
    );
    assert!(
        digits
            .iter()
            .all(|cluster| cluster.direction() == Direction::LeftToRight)
    );
    assert_eq!(right.height(), left.height());
    Ok(())
}

#[test]
fn clusters_cover_the_text_once_in_its_bidi_directions_without_spanning_other_runs()
-> Result<(), TestError> {
    let fonts = pinned_fonts()?;
    let text = "abcאבג🙂";
    let paragraph = plain(&fonts, text, pinned(14.0)?, &paragraph_style(Some(500.0))?)?;
    let clusters = paragraph.clusters();
    assert_eq!(
        texts_of(text, clusters.iter().map(Cluster::range)).concat(),
        text
    );
    assert!(
        clusters
            .iter()
            .any(|cluster| cluster.direction() == Direction::RightToLeft)
    );
    let c = clusters_in(&paragraph, text, "c");
    assert!(c.iter().all(|cluster| cluster.width().get() < 14.0 * 1.5));
    Ok(())
}

#[test]
fn combining_and_joined_sequences_are_one_cluster_with_carets_at_both_ends() -> Result<(), TestError>
{
    let fonts = pinned_fonts()?;
    let text = "e\u{301}👩\u{200d}💻z";
    let paragraph = plain(&fonts, text, pinned(14.0)?, &paragraph_style(Some(500.0))?)?;
    let offsets: Vec<_> = paragraph.carets().iter().map(Caret::offset).collect();
    assert_eq!(offsets, [0, 3, 14, 15]);
    assert_eq!(
        texts_of(text, paragraph.clusters().iter().map(Cluster::range)),
        ["e\u{301}", "👩\u{200d}💻", "z"]
    );
    Ok(())
}

#[test]
fn words_tile_the_text_and_start_at_each_word_between_whitespace() -> Result<(), TestError> {
    let fonts = pinned_fonts()?;
    let text = "  café 🦀 κόσμος  \nשלום world";
    let paragraph = plain(&fonts, text, pinned(14.0)?, &paragraph_style(Some(500.0))?)?;
    let mut words = Vec::new();
    let mut offset = 0;
    while offset < text.len() {
        let word = paragraph.word_at(offset);
        assert!(
            word.start <= offset && word.end > offset,
            "{offset}: {word:?}"
        );
        offset = word.end;
        words.push(word);
    }
    assert_eq!(texts_of(text, words.iter().cloned()).concat(), text);
    let shown: Vec<_> = texts_of(text, words.into_iter())
        .into_iter()
        .filter(|word| !word.trim().is_empty())
        .collect();
    assert_eq!(shown, ["café", "🦀", "κόσμος", "שלום", "world"]);
    assert_eq!(paragraph.word_at(text.len()), text.len()..text.len());
    Ok(())
}

#[test]
fn lines_end_after_their_hard_breaks_and_a_final_break_opens_an_empty_line() -> Result<(), TestError>
{
    let fonts = pinned_fonts()?;
    let lines = |text: &str, width| -> Result<Vec<Range<usize>>, TestError> {
        let paragraph = plain(&fonts, text, pinned(14.0)?, &paragraph_style(width)?)?;
        Ok(paragraph.lines().iter().map(Line::range).collect())
    };
    assert_eq!(lines("é🦀\nשלום\n", None)?, [0..7, 7..16, 16..16]);
    let text = "é🦀 alpha beta gamma";
    let wrapped = lines(text, Some(70.0))?;
    assert!(wrapped.len() > 1);
    let ends = wrapped.iter().map(|range| range.end);
    assert!(
        wrapped
            .iter()
            .skip(1)
            .map(|range| range.start)
            .eq(ends.clone().take(wrapped.len() - 1))
    );
    assert_eq!(wrapped.first().map(|range| range.start), Some(0));
    assert_eq!(wrapped.last().map(|range| range.end), Some(text.len()));
    Ok(())
}

#[test]
fn a_carriage_return_and_line_feed_break_once_without_a_caret_between_them() -> Result<(), TestError>
{
    let fonts = pinned_fonts()?;
    let text = "é\r\nabc\r\n";
    let paragraph = plain(&fonts, text, pinned(14.0)?, &paragraph_style(None)?)?;
    let lines: Vec<_> = paragraph.lines().iter().map(Line::range).collect();
    assert_eq!(lines, [0..4, 4..9, 9..9]);
    assert!(!(paragraph.carets().iter()).any(|caret| [3, 8].contains(&caret.offset())));
    assert_eq!(
        texts_of(text, paragraph.clusters().iter().map(Cluster::range)).concat(),
        text
    );
    Ok(())
}

#[test]
fn a_soft_wrap_keeps_a_caret_on_both_lines_and_a_caret_lookup_moves_to_the_later_line()
-> Result<(), TestError> {
    let fonts = pinned_fonts()?;
    let text = "e\u{301} 🙂 words that wrap onto several rows";
    let paragraph = plain(&fonts, text, pinned(20.0)?, &paragraph_style(Some(110.0))?)?;
    let carets = paragraph.carets();
    assert!(!carets.iter().any(|caret| caret.offset() == 1));
    assert!(
        carets
            .iter()
            .all(|caret| text.is_char_boundary(caret.offset()))
    );
    assert_eq!(carets.last().map(Caret::offset), Some(text.len()));
    let wrap = (carets.iter().zip(carets.iter().skip(1)))
        .find(|(end, start)| end.offset() == start.offset() && end.line() < start.line())
        .ok_or(TestError::Missing("soft wrap"))?;
    assert_eq!(paragraph.caret_at(wrap.0.offset()), Some(*wrap.1));
    Ok(())
}
