// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::clip::ClipSide;
use crate::coverage::inside_spans;
use crate::geometry::{AffineTransform, PixelExtent, PixelRect};
use crate::path::{FillRule, FlatSegment, PathData, flatten_path};
use crate::scalar::{ScalarError, whole_number_at_or_below};
use std::ops::Range;
use std::rc::Rc;

pub struct FlattenedPath {
    segments: Vec<FlatSegment>,
    rule: FillRule,
    top: f64,
    bottom: f64,
}

struct AreaClip {
    path: Rc<FlattenedPath>,
    side: ClipSide,
}

pub struct PathArea {
    filled: FlattenedPath,
    clips: Vec<AreaClip>,
    top: f64,
    bottom: f64,
}

type CellRuns = Vec<(f64, f64)>;

struct CellBand {
    rows: Range<u32>,
    runs: CellRuns,
}

impl FlattenedPath {
    pub fn new(
        path: &PathData,
        transform: AffineTransform,
        rule: FillRule,
    ) -> Result<Self, DrawError> {
        let segments = flatten_path(path, transform)?;
        let (top, bottom) =
            (segments.iter()).fold((f64::INFINITY, f64::NEG_INFINITY), |(top, bottom), s| {
                let (low, high) = s.y_range();
                (top.min(low), bottom.max(high))
            });
        Ok(Self {
            segments,
            rule,
            top,
            bottom,
        })
    }

    fn cell_runs(&self, centre_y: f64, width: f64) -> CellRuns {
        let first_cell_centred_beyond = |x: f64| (libm::floor(x - 0.5) + 1.0).clamp(0.0, width);
        let runs = (inside_spans(&self.segments, self.rule, centre_y).into_iter())
            .map(|(left, right)| {
                (
                    first_cell_centred_beyond(left),
                    first_cell_centred_beyond(right),
                )
            })
            .filter(|(left, right)| left < right)
            .collect();
        merge_runs(runs)
    }
}

impl PathArea {
    pub fn inside(
        path: &PathData,
        transform: AffineTransform,
        rule: FillRule,
    ) -> Result<Self, DrawError> {
        let filled = FlattenedPath::new(path, transform, rule)?;
        let (top, bottom) = (filled.top, filled.bottom);
        Ok(Self {
            filled,
            clips: Vec::new(),
            top,
            bottom,
        })
    }

    #[must_use]
    pub fn clipped(mut self, path: Rc<FlattenedPath>, side: ClipSide) -> Self {
        if side == ClipSide::Inside {
            self.top = self.top.max(path.top);
            self.bottom = self.bottom.min(path.bottom);
        }
        self.clips.push(AreaClip { path, side });
        self
    }

    fn reaches(&self, centre_y: f64) -> bool {
        self.top <= centre_y && centre_y < self.bottom
    }

    fn cell_runs(&self, centre_y: f64, width: f64) -> CellRuns {
        (self.clips.iter()).fold(self.filled.cell_runs(centre_y, width), |runs, clip| {
            if runs.is_empty() {
                return runs;
            }
            let clip_runs = clip.path.cell_runs(centre_y, width);
            match clip.side {
                ClipSide::Inside => intersect_runs(&runs, &clip_runs),
                ClipSide::Outside => subtract_runs(&runs, &clip_runs),
            }
        })
    }
}

fn first_row_centred_at_or_below(y: f64, height: u32) -> Result<u32, DrawError> {
    let row = libm::ceil(y - 0.5).clamp(0.0, f64::from(height));
    whole_number_at_or_below(row, height).ok_or(ScalarError::NotFinite(y).into())
}

pub fn cells_inside_areas(
    areas: &[PathArea],
    cells: PixelExtent,
) -> Result<Vec<PixelRect>, DrawError> {
    let width = f64::from(cells.width());
    let top = (areas.iter()).fold(f64::INFINITY, |top, area| top.min(area.top));
    let bottom = (areas.iter()).fold(f64::NEG_INFINITY, |bottom, area| bottom.max(area.bottom));
    let first_row = first_row_centred_at_or_below(top, cells.height())?;
    let end_row = first_row_centred_at_or_below(bottom, cells.height())?;
    let mut bands: Vec<CellBand> = Vec::new();
    for row in first_row..end_row {
        let centre_y = f64::from(row) + 0.5;
        let runs = (areas.iter())
            .filter(|area| area.reaches(centre_y))
            .fold(Vec::new(), |runs, area| {
                union_runs(&runs, &area.cell_runs(centre_y, width))
            });
        if runs.is_empty() {
            continue;
        }
        match bands.last_mut() {
            Some(above) if above.rows.end == row && above.runs == runs => above.rows.end = row + 1,
            _ => bands.push(CellBand {
                rows: row..row + 1,
                runs,
            }),
        }
    }
    (bands.iter())
        .flat_map(|band| {
            let (top, bottom) = (f64::from(band.rows.start), f64::from(band.rows.end));
            (band.runs.iter())
                .map(move |&(left, right)| PixelRect::from_edges(left, top, right, bottom))
        })
        .collect()
}

fn merge_runs(mut runs: CellRuns) -> CellRuns {
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: CellRuns = Vec::with_capacity(runs.len());
    for (left, right) in runs {
        match merged.last_mut() {
            Some(last) if left <= last.1 => last.1 = last.1.max(right),
            _ => merged.push((left, right)),
        }
    }
    merged
}

fn union_runs(first: &CellRuns, second: &CellRuns) -> CellRuns {
    merge_runs(first.iter().chain(second).copied().collect())
}

fn intersect_runs(first: &CellRuns, second: &CellRuns) -> CellRuns {
    let mut common = Vec::new();
    let (mut a, mut b) = (first.iter().peekable(), second.iter().peekable());
    while let (Some(&&(a_left, a_right)), Some(&&(b_left, b_right))) = (a.peek(), b.peek()) {
        let (left, right) = (a_left.max(b_left), a_right.min(b_right));
        if left < right {
            common.push((left, right));
        }
        if a_right < b_right {
            let _passed_run = a.next();
        } else {
            let _passed_run = b.next();
        }
    }
    common
}

fn subtract_runs(kept: &CellRuns, removed: &CellRuns) -> CellRuns {
    let mut remaining = Vec::new();
    for &(left, right) in kept {
        let mut start = left;
        for &(cut_left, cut_right) in removed {
            if cut_right <= start || right <= cut_left {
                continue;
            }
            if start < cut_left {
                remaining.push((start, cut_left));
            }
            start = start.max(cut_right);
        }
        if start < right {
            remaining.push((start, right));
        }
    }
    remaining
}

#[cfg(test)]
mod tests;
