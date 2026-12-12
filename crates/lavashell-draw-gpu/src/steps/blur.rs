// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurJob, BlurPass};
use crate::pass_constants::BlurScale;
use crate::pixel_ranges::covers_no_pixels;
use lavashell_draw::PixelRange;
use lavashell_draw_shaders::BlurStep;
use std::ops::Range;

const DOWNSAMPLE_BILINEAR_TAPS: u64 = 4;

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

    fn downsample_source_axis(self, needed: &Range<u32>, fine_size: u32) -> Range<u32> {
        if needed.start >= needed.end || fine_size == 0 {
            return 0..0;
        }
        let (start, end) = match self {
            Self::Half => (
                needed.start.saturating_mul(2).saturating_sub(1),
                needed.end.saturating_mul(2).saturating_add(1),
            ),
            Self::Quarter => (needed.start.saturating_mul(4), needed.end.saturating_mul(4)),
        };
        let start = start.min(fine_size);
        start..end.min(fine_size).max(start)
    }

    fn downsample_source_range(self, needed: &PixelRange, fine_size: [u32; 2]) -> PixelRange {
        PixelRange {
            columns: self.downsample_source_axis(&needed.columns, fine_size[0]),
            rows: self.downsample_source_axis(&needed.rows, fine_size[1]),
        }
    }
}

struct PyramidPlan {
    scales: Vec<BlurScale>,
    sizes: Vec<[u32; 2]>,
    needed: Vec<PixelRange>,
    downsample_written: Vec<PixelRange>,
    convolve_2d: bool,
}

fn expand_range(range: &PixelRange, [width, height]: [u32; 2], radius: u32) -> PixelRange {
    if covers_no_pixels(range) {
        return range.clone();
    }
    PixelRange {
        columns: range.columns.start.saturating_sub(radius)
            ..range.columns.end.saturating_add(radius).min(width),
        rows: range.rows.start.saturating_sub(radius)
            ..range.rows.end.saturating_add(radius).min(height),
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

fn bilinear_taps_1d(radius: u32) -> u64 {
    1 + 2 * u64::from(radius.div_ceil(2))
}

fn prefers_convolve_2d(
    needed: &[PixelRange],
    downsample_written: &[PixelRange],
    radius: u32,
) -> bool {
    let steps = downsample_written.len();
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
    let downsample_fetches: u64 = downsample_written
        .iter()
        .map(|range| range_area(range).saturating_mul(DOWNSAMPLE_BILINEAR_TAPS))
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
        let mut downsample_written = vec![
            PixelRange {
                columns: 0..0,
                rows: 0..0,
            };
            step_count
        ];
        if step_count > 0 {
            downsample_written[step_count - 1] =
                expand_range(&needed[step_count], sizes[step_count], self.radius);
            for level in (1..step_count).rev() {
                downsample_written[level - 1] =
                    scales[level].downsample_source_range(&downsample_written[level], sizes[level]);
            }
        }
        let convolve_2d = prefers_convolve_2d(&needed, &downsample_written, self.radius);
        PyramidPlan {
            scales,
            sizes,
            needed,
            downsample_written,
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
            downsample_written,
            convolve_2d,
        } = self.pyramid_plan();
        let steps = scales.len();
        let coarsest = sizes[steps];
        let coarsest_need = &needed[steps];
        let downsamples = scales.iter().zip(&sizes[1..]).zip(downsample_written).map(
            |((&scale, &size), written)| BlurPass {
                step: scale.downsample_step(),
                size,
                written,
            },
        );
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
