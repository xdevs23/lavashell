// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurJob, BlurPass};
use crate::pass_constants::BlurScale;
use crate::pixel_ranges::covers_no_pixels;
use lavashell_draw::PixelRange;
use lavashell_draw_shaders::BlurStep;
use std::ops::Range;

const DOWNSAMPLE_BILINEAR_TAPS: u64 = 4;
const DOWNSAMPLE4_BILINEAR_TAPS: u64 = 16;

impl BlurScale {
    const fn downsample_step(self) -> BlurStep {
        match self {
            Self::Half => BlurStep::Downsample,
            Self::Quarter => BlurStep::Downsample4,
        }
    }

    const fn upsample_step(self) -> BlurStep {
        match self {
            Self::Half => BlurStep::Upsample,
            Self::Quarter => BlurStep::Upsample4,
        }
    }

    const fn downsample_taps(self) -> u64 {
        match self {
            Self::Half => DOWNSAMPLE_BILINEAR_TAPS,
            Self::Quarter => DOWNSAMPLE4_BILINEAR_TAPS,
        }
    }

    fn upsample_source_axis(self, needed: &Range<u32>, coarse_size: u32) -> Range<u32> {
        if needed.start >= needed.end || coarse_size == 0 {
            return 0..0;
        }
        let (start, end) = match self {
            Self::Half => (
                needed.start.saturating_sub(1) / 2,
                (needed.end / 2).saturating_add(1),
            ),
            Self::Quarter => (
                needed.start.saturating_sub(2) / 4,
                (needed.end.saturating_add(1) / 4).saturating_add(1),
            ),
        };
        let start = start.min(coarse_size);
        start..end.min(coarse_size).max(start)
    }

    fn upsample_source_range(self, needed: &PixelRange, coarse_size: [u32; 2]) -> PixelRange {
        PixelRange {
            columns: self.upsample_source_axis(&needed.columns, coarse_size[0]),
            rows: self.upsample_source_axis(&needed.rows, coarse_size[1]),
        }
    }
}

struct PyramidPlan {
    scales: Vec<BlurScale>,
    sizes: Vec<[u32; 2]>,
    needed: Vec<PixelRange>,
    convolve_2d: bool,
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
    scales: &[BlurScale],
    sizes: &[[u32; 2]],
    needed: &[PixelRange],
    radius: u32,
) -> bool {
    let steps = scales.len();
    if steps == 0 {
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
    let Some(extra_fetches) = range_area(&needed[steps]).checked_mul(extra_taps) else {
        return false;
    };
    let downsample_fetches: u64 = scales
        .iter()
        .zip(&sizes[1..])
        .map(|(&scale, &size)| extent_area(size).saturating_mul(scale.downsample_taps()))
        .fold(0, u64::saturating_add);
    let upsample_fetches: u64 = needed[1..steps]
        .iter()
        .map(range_area)
        .fold(0, u64::saturating_add);
    extra_fetches < downsample_fetches.saturating_add(upsample_fetches)
}

impl BlurJob {
    fn step_scales(&self) -> impl Iterator<Item = BlurScale> {
        std::iter::repeat_n(BlurScale::Quarter, self.four_x_levels)
            .chain(std::iter::repeat_n(BlurScale::Half, self.two_x_levels))
    }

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
    pub fn final_upsample_scale(&self) -> Option<BlurScale> {
        self.step_scales().next()
    }

    #[must_use]
    pub fn scratch_size(&self) -> [u32; 2] {
        let read = self.read_size();
        self.final_upsample_scale()
            .map_or(read, |scale| scale.scaled_extent(read))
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
        let scales: Vec<BlurScale> = self.step_scales().collect();
        let step_count = scales.len();
        let mut sizes = Vec::with_capacity(step_count + 1);
        let mut current_size = self.read_size();
        sizes.push(current_size);
        for &scale in &scales {
            current_size = scale.scaled_extent(current_size);
            sizes.push(current_size);
        }
        let mut needed = Vec::with_capacity(step_count + 1);
        let mut current_need = self.local_written();
        needed.push(current_need.clone());
        for (&scale, &size) in scales.iter().zip(&sizes[1..]) {
            current_need = scale.upsample_source_range(&current_need, size);
            needed.push(current_need.clone());
        }
        let convolve_2d = prefers_convolve_2d(&scales, &sizes, &needed, self.radius);
        PyramidPlan {
            scales,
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
            scales,
            sizes,
            needed,
            convolve_2d,
        } = self.pyramid_plan();
        let steps = scales.len();
        let coarsest = sizes[steps];
        let coarsest_need = &needed[steps];
        let downsamples = scales
            .iter()
            .zip(&sizes[1..])
            .map(|(&scale, &size)| BlurPass {
                step: scale.downsample_step(),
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
        let upsamples = (1..steps).rev().map(|level| BlurPass {
            step: scales[level].upsample_step(),
            size: sizes[level],
            written: needed[level].clone(),
        });
        downsamples.chain(convolutions).chain(upsamples).collect()
    }
}
