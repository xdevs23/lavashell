// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::PixelRange;
use std::ops::Range;

#[must_use]
pub(crate) fn overlap(a: &PixelRange, b: &PixelRange) -> PixelRange {
    let within = |a: &Range<u32>, b: &Range<u32>| {
        let start = a.start.max(b.start);
        start..a.end.min(b.end).max(start)
    };
    PixelRange {
        columns: within(&a.columns, &b.columns),
        rows: within(&a.rows, &b.rows),
    }
}

#[must_use]
pub(crate) fn covers_no_pixels(range: &PixelRange) -> bool {
    range.columns.is_empty() || range.rows.is_empty()
}

#[must_use]
pub(crate) fn non_empty_overlap(a: &PixelRange, b: &PixelRange) -> Option<PixelRange> {
    let shared = overlap(a, b);
    (!covers_no_pixels(&shared)).then_some(shared)
}

#[must_use]
pub(crate) fn covers(outer: &PixelRange, inner: &PixelRange) -> bool {
    outer.columns.start <= inner.columns.start
        && outer.columns.end >= inner.columns.end
        && outer.rows.start <= inner.rows.start
        && outer.rows.end >= inner.rows.end
}

pub fn covering<'a>(ranges: impl IntoIterator<Item = &'a PixelRange>) -> Option<PixelRange> {
    let span = |a: &Range<u32>, b: &Range<u32>| a.start.min(b.start)..a.end.max(b.end);
    (ranges.into_iter())
        .filter(|range| !covers_no_pixels(range))
        .cloned()
        .reduce(|a, b| PixelRange {
            columns: span(&a.columns, &b.columns),
            rows: span(&a.rows, &b.rows),
        })
}
