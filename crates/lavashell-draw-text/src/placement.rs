// SPDX-License-Identifier: GPL-3.0-only
use crate::breaking::LineGraphemes;
use crate::segments::Grapheme;
use crate::style::{Direction, HorizontalAlignment};
use unicode_bidi::{BidiInfo, Level};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlacedBox {
    pub left: f64,
    pub width: f64,
    pub direction: Direction,
}

pub(crate) struct PlacedLine {
    pub boxes: Vec<PlacedBox>,
    pub content: (f64, f64),
    pub end_x: f64,
    pub ellipsis_left: Option<f64>,
}

pub(crate) fn place_line(
    bidi: &BidiInfo<'_>,
    graphemes: &[Grapheme],
    line: &LineGraphemes,
    ellipsis_width: Option<f64>,
    base: Level,
) -> PlacedLine {
    let shown = &graphemes[line.shown.clone()];
    let byte_range =
        (shown.first().zip(shown.last())).map(|(first, last)| first.range.start..last.range.end);
    let paragraph = (byte_range.as_ref())
        .and_then(|range| (bidi.paragraphs.iter()).find(|info| info.range.contains(&range.start)));
    let level = paragraph.map_or(base, |paragraph| paragraph.level);
    let direction = Direction::of_level(level);
    let ellipsis_first = level.is_rtl();
    let mut x = ellipsis_width.filter(|_| ellipsis_first).unwrap_or(0.0);
    let mut visual = Vec::with_capacity(shown.len());
    if let (Some(paragraph), Some(range)) = (paragraph, byte_range) {
        let (levels, runs) = bidi.visual_runs(paragraph, range);
        for run in runs {
            let from = shown.partition_point(|grapheme| grapheme.range.start < run.start);
            let to = shown.partition_point(|grapheme| grapheme.range.start < run.end);
            let run_direction = Direction::of_level(levels[run.start]);
            for step in 0..to - from {
                let index = match run_direction {
                    Direction::LeftToRight => from + step,
                    Direction::RightToLeft => to - 1 - step,
                };
                let width = shown[index].advance;
                visual.push((
                    index,
                    PlacedBox {
                        left: x,
                        width,
                        direction: run_direction,
                    },
                ));
                x += width;
            }
        }
    }
    visual.sort_by_key(|&(index, _)| index);
    let boxes: Vec<PlacedBox> = visual.into_iter().map(|(_, placed)| placed).collect();
    let ellipsis_left = if ellipsis_first { 0.0 } else { x };
    let ellipsis = ellipsis_width.map(|width| (ellipsis_left, ellipsis_left + width));
    let content_count = shown.len()
        - (shown.iter().rev())
            .take_while(|grapheme| grapheme.whitespace)
            .count();
    let start_point = if ellipsis_first { x } else { 0.0 };
    let content = (boxes.iter().take(content_count))
        .map(|placed| (placed.left, placed.left + placed.width))
        .chain(ellipsis)
        .reduce(|(left, right), (other_left, other_right)| {
            (left.min(other_left), right.max(other_right))
        })
        .unwrap_or((start_point, start_point));
    let elided_x = if ellipsis_first {
        ellipsis_width.unwrap_or(0.0)
    } else {
        x
    };
    let end_x = if line.elided.is_empty() {
        boxes.last().map_or(content.0, |last| match last.direction {
            Direction::LeftToRight => last.left + last.width,
            Direction::RightToLeft => last.left,
        })
    } else {
        elided_x
    };
    let elided = line.elided.clone().map(|_| PlacedBox {
        left: elided_x,
        width: 0.0,
        direction,
    });
    PlacedLine {
        boxes: boxes.into_iter().chain(elided).collect(),
        content,
        end_x,
        ellipsis_left: ellipsis.map(|(left, _)| left),
    }
}

impl PlacedBox {
    pub fn leading_edge(&self) -> f64 {
        match self.direction {
            Direction::LeftToRight => self.left,
            Direction::RightToLeft => self.left + self.width,
        }
    }
}

impl PlacedLine {
    pub fn content_width(&self) -> f64 {
        self.content.1 - self.content.0
    }

    pub fn align(&mut self, alignment: HorizontalAlignment, width: f64) {
        let (left, right) = self.content;
        let shift = match alignment {
            HorizontalAlignment::Left => -left,
            HorizontalAlignment::Center => (width - (right - left)) / 2.0 - left,
            HorizontalAlignment::Right => width - right,
        };
        for placed in &mut self.boxes {
            placed.left += shift;
        }
        self.content = (left + shift, right + shift);
        self.end_x += shift;
        self.ellipsis_left = self.ellipsis_left.map(|left| left + shift);
    }
}
