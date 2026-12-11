// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurJob, BlurPass};
use crate::pixel_ranges::covers_no_pixels;
use lavashell_draw::PixelRange;
use lavashell_draw_shaders::BlurStep;
use std::iter::successors;
use std::ops::Range;

const DOWNSAMPLE_BILINEAR_TAPS: u64 = 4;

struct PyramidPlan {
    sizes: Vec<[u32; 2]>,
    needed: Vec<PixelRange>,
    convolve_2d: bool,
}

fn upsample_source_axis(needed: &Range<u32>, coarse_size: u32) -> Range<u32> {
    if needed.start >= needed.end || coarse_size == 0 {
        return 0..0;
    }
    let start = (needed.start.saturating_sub(1) / 2).min(coarse_size);
    let end = ((needed.end / 2).saturating_add(1)).min(coarse_size);
    start..end.max(start)
}

fn upsample_source_range(needed: &PixelRange, coarse_size: [u32; 2]) -> PixelRange {
    PixelRange {
        columns: upsample_source_axis(&needed.columns, coarse_size[0]),
        rows: upsample_source_axis(&needed.rows, coarse_size[1]),
    }
}

fn convolve_rows_written(need: &PixelRange, height: u32, radius: u32) -> PixelRange {
    if covers_no_pixels(need) {
        return need.clone();
    }
    PixelRange {
        columns: need.columns.clone(),
        rows: need.rows.start.saturating_sub(radius)
            ..need.rows.end.saturating_add(radius).min(height),
    }
}

fn range_area(range: &PixelRange) -> u64 {
    u64::from(range.columns.end.saturating_sub(range.columns.start))
        * u64::from(range.rows.end.saturating_sub(range.rows.start))
}

fn extent_area([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

fn bilinear_taps_1d(radius: u32) -> u64 {
    1 + 2 * u64::from(radius.div_ceil(2))
}

fn prefers_convolve_2d(
    levels: usize,
    sizes: &[[u32; 2]],
    needed: &[PixelRange],
    radius: u32,
) -> bool {
    if levels == 0 {
        return false;
    }
    let taps = bilinear_taps_1d(radius);
    let extra_taps = match taps.checked_mul(taps) {
        Some(taps_2d) => taps_2d.saturating_sub(2 * taps),
        None => return false,
    };
    if extra_taps == 0 {
        return true;
    }
    let Some(extra_fetches) = range_area(&needed[levels]).checked_mul(extra_taps) else {
        return false;
    };
    let downsample_fetches: u64 = sizes[1..]
        .iter()
        .map(|&size| extent_area(size).saturating_mul(DOWNSAMPLE_BILINEAR_TAPS))
        .fold(0, u64::saturating_add);
    let upsample_fetches: u64 = needed[1..levels]
        .iter()
        .map(range_area)
        .fold(0, u64::saturating_add);
    extra_fetches < downsample_fetches.saturating_add(upsample_fetches)
}

impl BlurJob {
    #[must_use]
    pub const fn read_size(&self) -> [u32; 2] {
        [
            self.read
                .columns
                .end
                .saturating_sub(self.read.columns.start),
            self.read.rows.end.saturating_sub(self.read.rows.start),
        ]
    }

    #[must_use]
    pub const fn scratch_size(&self) -> [u32; 2] {
        let [width, height] = self.read_size();
        if self.levels == 0 {
            [width, height]
        } else {
            [width.div_ceil(2), height.div_ceil(2)]
        }
    }

    fn local_written(&self) -> PixelRange {
        let axis = |written: &Range<u32>, read: &Range<u32>| {
            let start = written.start.clamp(read.start, read.end) - read.start;
            let end = written.end.clamp(read.start, read.end) - read.start;
            start..end.max(start)
        };
        PixelRange {
            columns: axis(&self.written.columns, &self.read.columns),
            rows: axis(&self.written.rows, &self.read.rows),
        }
    }

    fn pyramid_plan(&self) -> PyramidPlan {
        let halved = |[width, height]: [u32; 2]| [width.div_ceil(2), height.div_ceil(2)];
        let sizes: Vec<[u32; 2]> = successors(Some(self.read_size()), |&size| Some(halved(size)))
            .take(self.levels + 1)
            .collect();
        let mut needed = Vec::with_capacity(self.levels + 1);
        let mut current = self.local_written();
        needed.push(current.clone());
        for &size in &sizes[1..] {
            current = upsample_source_range(&current, size);
            needed.push(current.clone());
        }
        let convolve_2d = prefers_convolve_2d(self.levels, &sizes, &needed, self.radius);
        PyramidPlan {
            sizes,
            needed,
            convolve_2d,
        }
    }

    #[must_use]
    pub(crate) fn uses_convolve_2d(&self) -> bool {
        self.pyramid_plan().convolve_2d
    }

    #[must_use]
    pub fn pass_sequence(&self) -> Vec<BlurPass> {
        let PyramidPlan {
            sizes,
            needed,
            convolve_2d,
        } = self.pyramid_plan();
        let coarsest = sizes[self.levels];
        let coarsest_need = &needed[self.levels];
        let downsamples = sizes[1..].iter().map(|&size| BlurPass {
            step: BlurStep::Downsample,
            size,
            written: PixelRange {
                columns: 0..size[0],
                rows: 0..size[1],
            },
        });
        let convolutions = if convolve_2d {
            vec![BlurPass {
                step: BlurStep::Convolve2d,
                size: coarsest,
                written: coarsest_need.clone(),
            }]
        } else {
            vec![
                BlurPass {
                    step: BlurStep::ConvolveRows,
                    size: coarsest,
                    written: convolve_rows_written(coarsest_need, coarsest[1], self.radius),
                },
                BlurPass {
                    step: BlurStep::ConvolveColumns,
                    size: coarsest,
                    written: coarsest_need.clone(),
                },
            ]
        };
        let upsamples = (1..self.levels).rev().map(|level| BlurPass {
            step: BlurStep::Upsample,
            size: sizes[level],
            written: needed[level].clone(),
        });
        downsamples.chain(convolutions).chain(upsamples).collect()
    }
}
