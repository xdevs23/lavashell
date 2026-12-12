// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    BlurEdgeMode, BlurPyramidPlan, DrawError, PixelExtent, PixelRange, WorkingImage, WorkingPixel,
};

#[derive(Debug)]
pub(crate) struct BlurredRegion {
    origin: (u32, u32),
    image: WorkingImage,
}

impl BlurredRegion {
    pub(crate) fn pixel(&self, x: u32, y: u32) -> WorkingPixel {
        self.image.pixel(x - self.origin.0, y - self.origin.1)
    }
}

pub(crate) fn blur_region(
    image: &WorkingImage,
    plan: BlurPyramidPlan,
    written: &PixelRange,
) -> Result<BlurredRegion, DrawError> {
    let read = plan.read_region(written, image.extent())?;
    let read_extent = PixelExtent::new(
        read.columns.end - read.columns.start,
        read.rows.end - read.rows.start,
    )?;
    Ok(BlurredRegion {
        origin: (read.columns.start, read.rows.start),
        image: blur_pyramid(&copy_region(image, &read, read_extent), plan)?,
    })
}

#[derive(Clone, Copy)]
enum PyramidFactor {
    Two,
    Four,
}

impl PyramidFactor {
    const fn divisor(self) -> u32 {
        match self {
            Self::Two => 2,
            Self::Four => 4,
        }
    }
}

fn blur_pyramid(image: &WorkingImage, plan: BlurPyramidPlan) -> Result<WorkingImage, DrawError> {
    let mut steps = Vec::new();
    let mut coarsest = image.clone();
    for _ in 0..plan.four_x_levels() {
        steps.push((coarsest.extent(), PyramidFactor::Four));
        coarsest = downsample(&coarsest, PyramidFactor::Four, plan.edge_mode())?;
    }
    for _ in 0..plan.two_x_levels() {
        steps.push((coarsest.extent(), PyramidFactor::Two));
        coarsest = downsample(&coarsest, PyramidFactor::Two, plan.edge_mode())?;
    }
    let mut blurred = convolve_separable(&coarsest, plan);
    for &(finer, factor) in steps.iter().rev() {
        blurred = upsample(&blurred, finer, factor, plan.edge_mode());
    }
    Ok(blurred)
}

fn convolve_separable(image: &WorkingImage, plan: BlurPyramidPlan) -> WorkingImage {
    let kernel = plan.residual_kernel();
    let radius = i64::from(plan.residual_radius());
    let along = |source: &WorkingImage, step: (i64, i64)| {
        let mut result = WorkingImage::transparent(source.extent());
        for (x, y) in pixels_of(source.extent()) {
            let (xi, yi) = (i64::from(x), i64::from(y));
            *result.pixel_mut(x, y) = (kernel.iter().zip(-radius..))
                .map(|(&weight, offset)| {
                    let (x, y) = (xi + offset * step.0, yi + offset * step.1);
                    sample_at_edge(source, x, y, plan.edge_mode()) * weight
                })
                .fold(WorkingPixel::TRANSPARENT, |sum, sample| sum + sample);
        }
        result
    };
    along(&along(image, (1, 0)), (0, 1))
}

fn pixels_of(extent: PixelExtent) -> impl Iterator<Item = (u32, u32)> {
    (0..extent.height()).flat_map(move |y| (0..extent.width()).map(move |x| (x, y)))
}

fn downsample(
    image: &WorkingImage,
    factor: PyramidFactor,
    edge_mode: BlurEdgeMode,
) -> Result<WorkingImage, DrawError> {
    let divisor = factor.divisor();
    let stride = i64::from(divisor);
    let taps_2 = BlurPyramidPlan::downsample_taps();
    let taps_4 = BlurPyramidPlan::downsample4_taps();
    let taps: &[(i8, f64)] = match factor {
        PyramidFactor::Two => &taps_2,
        PyramidFactor::Four => &taps_4,
    };
    let extent = image.extent();
    let scaled = PixelExtent::new(
        extent.width().div_ceil(divisor),
        extent.height().div_ceil(divisor),
    )?;
    let along = |source: &WorkingImage, result_extent: PixelExtent, step: (i64, i64)| {
        let mut result = WorkingImage::transparent(result_extent);
        for (x, y) in pixels_of(result_extent) {
            let (xi, yi) = (i64::from(x), i64::from(y));
            let base = (
                if step.0 == 0 { xi } else { xi * stride },
                if step.1 == 0 { yi } else { yi * stride },
            );
            *result.pixel_mut(x, y) = (taps.iter())
                .map(|&(offset, weight)| {
                    let offset = i64::from(offset);
                    sample_at_edge(
                        source,
                        base.0 + offset * step.0,
                        base.1 + offset * step.1,
                        edge_mode,
                    ) * weight
                })
                .fold(WorkingPixel::TRANSPARENT, |sum, sample| sum + sample);
        }
        result
    };
    let across = PixelExtent::new(scaled.width(), extent.height())?;
    Ok(along(&along(image, across, (1, 0)), scaled, (0, 1)))
}

fn upsample(
    image: &WorkingImage,
    finer: PixelExtent,
    factor: PyramidFactor,
    edge_mode: BlurEdgeMode,
) -> WorkingImage {
    let near_weight = BlurPyramidPlan::upsample_near_weight();
    let [w0, w1, w2, w3] = BlurPyramidPlan::upsample4_weights_after();
    let source_and_weight = |destination: u32| {
        let index = i64::from(destination);
        match factor {
            PyramidFactor::Two => {
                let near_is_after = destination.is_multiple_of(2);
                let first = (index - 1).div_euclid(2);
                let weight_after = if near_is_after {
                    near_weight
                } else {
                    1.0 - near_weight
                };
                (first, weight_after)
            }
            PyramidFactor::Four => {
                let first = (index - 2).div_euclid(4);
                let weight_after = match destination % 4 {
                    0 => w0,
                    1 => w1,
                    2 => w2,
                    _ => w3,
                };
                (first, weight_after)
            }
        }
    };
    let mut result = WorkingImage::transparent(finer);
    for (x, y) in pixels_of(finer) {
        let ((x0, tx), (y0, ty)) = (source_and_weight(x), source_and_weight(y));
        let sample = |dx: i64, dy: i64| sample_at_edge(image, x0 + dx, y0 + dy, edge_mode);
        *result.pixel_mut(x, y) = sample(0, 0) * ((1.0 - tx) * (1.0 - ty))
            + sample(1, 0) * (tx * (1.0 - ty))
            + sample(0, 1) * ((1.0 - tx) * ty)
            + sample(1, 1) * (tx * ty);
    }
    result
}

fn sample_at_edge(image: &WorkingImage, x: i64, y: i64, edge_mode: BlurEdgeMode) -> WorkingPixel {
    let inside = |value: i64, size: u32| {
        let size = i64::from(size);
        let inside = match edge_mode {
            BlurEdgeMode::Decal => (0..size).contains(&value).then_some(value),
            BlurEdgeMode::Clamp => Some(value.clamp(0, size - 1)),
        };
        inside.and_then(|value| u32::try_from(value).ok())
    };
    let extent = image.extent();
    match (inside(x, extent.width()), inside(y, extent.height())) {
        (Some(x), Some(y)) => image.pixel(x, y),
        (None, _) | (_, None) => WorkingPixel::TRANSPARENT,
    }
}

fn copy_region(image: &WorkingImage, region: &PixelRange, extent: PixelExtent) -> WorkingImage {
    let mut copy = WorkingImage::transparent(extent);
    let columns = region.column_offsets();
    for (copy_row, y) in (0..).zip(region.rows.clone()) {
        copy.row_mut(copy_row)
            .copy_from_slice(&image.row(y)[columns.clone()]);
    }
    copy
}

#[cfg(test)]
mod tests;
