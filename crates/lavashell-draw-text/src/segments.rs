// SPDX-License-Identifier: GPL-3.0-only
use crate::error::TextError;
use crate::faces::FaceKey;
use crate::shaping::ShapedGlyph;
use harfrust::Script;
use icu_properties::CodePointMapData;
use icu_properties::props::LineBreak;
use icu_segmenter::options::{LineBreakOptions, WordBreakInvariantOptions};
use icu_segmenter::{GraphemeClusterSegmenter, LineSegmenter, WordSegmenter};
use std::collections::BTreeSet;
use std::ops::Range;
use unicode_bidi::Level;

pub(crate) struct Grapheme {
    pub range: Range<usize>,
    pub face: FaceKey,
    pub level: Level,
    pub script: Option<Script>,
    pub hard_break: bool,
    pub whitespace: bool,
    pub advance: f64,
    pub glyphs: Vec<ShapedGlyph>,
    pub cluster_graphemes: usize,
}

impl Grapheme {
    pub fn shapes_with(&self, other: &Self) -> bool {
        self.shaping_run() == other.shaping_run()
    }

    fn shaping_run(&self) -> (FaceKey, Level, Option<Script>, bool) {
        (self.face, self.level, self.script, self.hard_break)
    }
}

// https://www.unicode.org/reports/tr14/#BK
pub(crate) fn forces_a_break(character: char) -> bool {
    matches!(
        CodePointMapData::<LineBreak>::new().get(character),
        LineBreak::MandatoryBreak
            | LineBreak::CarriageReturn
            | LineBreak::LineFeed
            | LineBreak::NextLine
    )
}

pub(crate) fn grapheme_ranges(text: &str) -> Vec<Range<usize>> {
    let boundaries: Vec<_> = GraphemeClusterSegmenter::new().segment_str(text).collect();
    (boundaries.iter().zip(boundaries.iter().skip(1)))
        .map(|(&start, &end)| start..end)
        .collect()
}

pub(crate) fn line_break_offsets(text: &str) -> BTreeSet<usize> {
    (LineSegmenter::new_auto(LineBreakOptions::default()))
        .segment_str(text)
        .collect()
}

pub(crate) fn word_boundaries(text: &str) -> Vec<usize> {
    (WordSegmenter::new_auto(WordBreakInvariantOptions::default()))
        .segment_str(text)
        .collect()
}

pub(crate) fn resolved_scripts(text: &str, graphemes: &[Range<usize>]) -> Vec<Option<Script>> {
    let own: Vec<_> = (graphemes.iter())
        .map(|range| {
            (text[range.clone()].chars())
                .map(|character| harfrust::unicode::script(u32::from(character)))
                .find(|script| ![Script::COMMON, Script::INHERITED].contains(script))
        })
        .collect();
    let first = own.iter().flatten().next().copied();
    let mut earlier = None;
    (own.into_iter())
        .map(|script| {
            earlier = script.or(earlier);
            earlier.or(first)
        })
        .collect()
}

pub(crate) fn float_of_count(count: usize) -> Result<f64, TextError> {
    u32::try_from(count)
        .map(f64::from)
        .map_err(|_beyond_shaping| TextError::TextTooLong { length: count })
}
