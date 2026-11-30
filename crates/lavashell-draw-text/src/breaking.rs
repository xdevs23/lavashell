// SPDX-License-Identifier: GPL-3.0-only
use crate::segments::{Grapheme, line_break_offsets};
use std::num::NonZeroUsize;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineGraphemes {
    pub shown: Range<usize>,
    pub elided: Range<usize>,
    pub hard_break: bool,
}

pub(crate) struct Wrapping {
    pub lines: Vec<LineGraphemes>,
    pub min_intrinsic_width: f64,
    pub max_intrinsic_width: f64,
}

struct OpenLine {
    start: usize,
    width: f64,
}

pub(crate) fn wrap(text: &str, graphemes: &[Grapheme], width: Option<f64>) -> Wrapping {
    let fits = |extent: f64| width.is_none_or(|width| extent <= width);
    let opportunities = line_break_offsets(text);
    let mut lines = Vec::new();
    let mut line = OpenLine {
        start: 0,
        width: 0.0,
    };
    let mut close = |line: &mut OpenLine, end: usize, hard_break: bool| {
        lines.push(LineGraphemes {
            shown: line.start..end,
            elided: end..end,
            hard_break,
        });
        *line = OpenLine {
            start: end,
            width: 0.0,
        };
    };
    let (mut min_intrinsic_width, mut max_intrinsic_width) = (0.0_f64, 0.0_f64);
    let (mut segment_start, mut hard_line_start) = (0, 0);
    for (index, grapheme) in graphemes.iter().enumerate() {
        if !grapheme.hard_break && !opportunities.contains(&grapheme.range.end) {
            continue;
        }
        let end = index + 1;
        let segment = &graphemes[segment_start..end];
        let content = content_width(segment);
        min_intrinsic_width = min_intrinsic_width.max(content);
        if line.start < segment_start && !fits(line.width + content) {
            close(&mut line, segment_start, false);
        }
        if line.start == segment_start && !fits(content) {
            for (index, grapheme) in (segment_start..).zip(segment) {
                if line.start < index
                    && !grapheme.whitespace
                    && !fits(line.width + grapheme.advance)
                {
                    close(&mut line, index, false);
                }
                line.width += grapheme.advance;
            }
        } else {
            line.width += total_width(segment);
        }
        if grapheme.hard_break {
            max_intrinsic_width =
                max_intrinsic_width.max(content_width(&graphemes[hard_line_start..end]));
            hard_line_start = end;
            close(&mut line, end, true);
        }
        segment_start = end;
    }
    max_intrinsic_width = max_intrinsic_width.max(content_width(&graphemes[hard_line_start..]));
    close(&mut line, graphemes.len(), false);
    Wrapping {
        lines,
        min_intrinsic_width,
        max_intrinsic_width,
    }
}

pub(crate) fn truncate(lines: &mut Vec<LineGraphemes>, max_lines: NonZeroUsize) {
    let Some(end) = lines.last().map(|last| last.shown.end) else {
        return;
    };
    if lines.len() <= max_lines.get() {
        return;
    }
    lines.truncate(max_lines.get());
    if let Some(last) = lines.last_mut() {
        last.elided = last.shown.end..end;
        last.hard_break = false;
    }
}

pub(crate) fn make_room(line: &mut LineGraphemes, graphemes: &[Grapheme], width: Option<f64>) {
    let mut shown = total_width(&graphemes[line.shown.clone()]);
    while let Some(last) = graphemes
        .get(line.shown.clone())
        .and_then(<[Grapheme]>::last)
    {
        if !last.whitespace && width.is_none_or(|width| shown <= width) {
            return;
        }
        shown -= last.advance;
        line.shown.end -= 1;
        line.elided.start -= 1;
    }
}

pub(crate) fn content_width(graphemes: &[Grapheme]) -> f64 {
    let content = graphemes.len()
        - (graphemes.iter().rev())
            .take_while(|grapheme| grapheme.whitespace)
            .count();
    total_width(&graphemes[..content])
}

fn total_width(graphemes: &[Grapheme]) -> f64 {
    graphemes.iter().map(|grapheme| grapheme.advance).sum()
}
