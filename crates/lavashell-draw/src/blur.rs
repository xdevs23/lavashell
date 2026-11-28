// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::WorkingPixel;
use crate::geometry::{PixelExtent, PixelRange, PixelRect};
use crate::image::WorkingImage;
use crate::scalar::{PositiveScalar, whole_number_at_or_below};
use lavashell_enum_values::enum_with_values;

const DOWNSAMPLE_TAPS: [(i8, f64); 4] = [(-1, 0.125), (0, 0.375), (1, 0.375), (2, 0.125)];
const DOWNSAMPLE_CENTER: f64 = 0.5;
const UPSAMPLE_NEAR_WEIGHT: f64 = 0.75;
const UPSAMPLE_NEAR_DISTANCE: f64 = 0.5;
const UPSAMPLE_FAR_DISTANCE: f64 = 1.5;
const KERNEL_REACH_SIGMAS: f64 = 3.5;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum BlurEdgeMode {
        Decal,
        Clamp,
    }

    pub const ALL;
}

fn downsample_variance() -> f64 {
    (DOWNSAMPLE_TAPS.iter())
        .map(|&(offset, weight)| weight * (f64::from(offset) - DOWNSAMPLE_CENTER).powi(2))
        .sum()
}

fn upsample_variance() -> f64 {
    UPSAMPLE_NEAR_WEIGHT * UPSAMPLE_NEAR_DISTANCE.powi(2)
        + (1.0 - UPSAMPLE_NEAR_WEIGHT) * UPSAMPLE_FAR_DISTANCE.powi(2)
}

fn variance_added_by_level(level: u32) -> f64 {
    (downsample_variance() + upsample_variance()) * libm::pow(4.0, f64::from(level))
}

fn smallest_residual_variance(levels: u32) -> f64 {
    variance_added_by_level(levels)
}

fn halvings_to_one_pixel(extent: PixelExtent) -> u32 {
    let mut size = extent.width().max(extent.height());
    let mut halvings = 0;
    while size > 1 {
        size = size.div_ceil(2);
        halvings += 1;
    }
    halvings
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurPyramidPlan {
    sigma: PositiveScalar,
    downsample_levels: u32,
    residual_sigma: f64,
    residual_radius: u32,
    edge_mode: BlurEdgeMode,
}

impl BlurPyramidPlan {
    pub fn plan(
        sigma: PositiveScalar,
        edge_mode: BlurEdgeMode,
        extent: PixelExtent,
    ) -> Result<Self, DrawError> {
        let variance = sigma.get() * sigma.get();
        let mut downsample_levels = 0;
        let mut pyramid_variance = 0.0;
        while downsample_levels < halvings_to_one_pixel(extent)
            && pyramid_variance
                + variance_added_by_level(downsample_levels)
                + smallest_residual_variance(downsample_levels + 1)
                <= variance
        {
            pyramid_variance += variance_added_by_level(downsample_levels);
            downsample_levels += 1;
        }
        let residual_variance =
            (variance - pyramid_variance) / libm::pow(4.0, f64::from(downsample_levels));
        let residual_radius = whole_number_at_or_below(
            libm::ceil(KERNEL_REACH_SIGMAS * libm::sqrt(residual_variance)),
            PixelExtent::LARGEST.width(),
        )
        .ok_or(DrawError::BlurTooWide { sigma: sigma.get() })?;
        Ok(Self {
            sigma,
            downsample_levels,
            residual_sigma: gaussian_parameter_with_variance(residual_variance, residual_radius),
            residual_radius,
            edge_mode,
        })
    }

    pub(crate) fn largest_reach(sigma: PositiveScalar) -> Result<f64, DrawError> {
        Ok(Self::plan(sigma, BlurEdgeMode::Decal, PixelExtent::LARGEST)?.reach())
    }

    #[must_use]
    pub const fn downsample_taps() -> [(i8, f64); 4] {
        DOWNSAMPLE_TAPS
    }

    #[must_use]
    pub const fn upsample_near_weight() -> f64 {
        UPSAMPLE_NEAR_WEIGHT
    }

    #[must_use]
    pub const fn downsample_levels(self) -> u32 {
        self.downsample_levels
    }

    #[must_use]
    pub const fn residual_sigma(self) -> f64 {
        self.residual_sigma
    }

    #[must_use]
    pub const fn residual_radius(self) -> u32 {
        self.residual_radius
    }

    #[must_use]
    pub const fn edge_mode(self) -> BlurEdgeMode {
        self.edge_mode
    }

    fn coarsest_pixel(self) -> f64 {
        libm::pow(2.0, f64::from(self.downsample_levels))
    }

    #[must_use]
    pub fn reach(self) -> f64 {
        KERNEL_REACH_SIGMAS * self.sigma.get() + 4.0 * self.coarsest_pixel()
    }

    pub fn read_region(
        self,
        written: &PixelRange,
        extent: PixelExtent,
    ) -> Result<PixelRange, DrawError> {
        let edge = |position: u32| f64::from(position);
        let read = PixelRect::from_edges(
            edge(written.columns.start),
            edge(written.rows.start),
            edge(written.columns.end),
            edge(written.rows.end),
        )?
        .grown(self.reach())?
        .pixel_range(extent)
        .ok_or(DrawError::GeometryOverflow)?;
        let alignment = self.coarsest_pixel();
        let aligned = |start: u32| {
            whole_number_at_or_below(libm::floor(edge(start) / alignment) * alignment, start)
                .ok_or(DrawError::GeometryOverflow)
        };
        Ok(PixelRange {
            columns: aligned(read.columns.start)?..read.columns.end,
            rows: aligned(read.rows.start)?..read.rows.end,
        })
    }

    #[must_use]
    pub fn residual_kernel(self) -> Vec<f64> {
        gaussian_kernel(self.residual_sigma, self.residual_radius)
    }
}

fn kernel_offsets(radius: u32) -> impl Iterator<Item = f64> {
    (0..=2 * radius).map(move |tap| f64::from(tap) - f64::from(radius))
}

pub(crate) fn gaussian_kernel(sigma: f64, radius: u32) -> Vec<f64> {
    let weights: Vec<f64> = kernel_offsets(radius)
        .map(|offset| {
            if sigma > 0.0 {
                libm::exp(-(offset * offset) / (2.0 * sigma * sigma))
            } else {
                f64::from(u8::from(offset == 0.0))
            }
        })
        .collect();
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
}

fn kernel_variance(kernel: &[f64], radius: u32) -> f64 {
    (kernel_offsets(radius).zip(kernel))
        .map(|(offset, weight)| weight * offset * offset)
        .sum()
}

fn gaussian_parameter_with_variance(variance: f64, radius: u32) -> f64 {
    if variance <= 0.0 || radius == 0 {
        return 0.0;
    }
    let variance_at = |sigma: f64| kernel_variance(&gaussian_kernel(sigma, radius), radius);
    let mut high = libm::sqrt(variance) + 1.0;
    while variance_at(high) < variance {
        high *= 2.0;
    }
    let mut low = 0.0;
    loop {
        let middle = f64::midpoint(low, high);
        if middle <= low || middle >= high {
            return middle;
        }
        if variance_at(middle) < variance {
            low = middle;
        } else {
            high = middle;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlurredRegion {
    origin: (u32, u32),
    image: WorkingImage,
}

impl BlurredRegion {
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> WorkingPixel {
        self.image.pixel(x - self.origin.0, y - self.origin.1)
    }
}

pub fn blur_region(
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
        image: blur_pyramid(&image.copy_of(&read, read_extent), plan)?,
    })
}

pub(crate) fn blur_pyramid(
    image: &WorkingImage,
    plan: BlurPyramidPlan,
) -> Result<WorkingImage, DrawError> {
    let mut finer_extents = Vec::new();
    let mut coarsest = image.clone();
    for _level in 0..plan.downsample_levels {
        finer_extents.push(coarsest.extent());
        coarsest = downsample(&coarsest, plan.edge_mode)?;
    }
    let mut blurred = convolve_separable(&coarsest, &plan.residual_kernel(), plan.edge_mode);
    for &finer in finer_extents.iter().rev() {
        blurred = upsample(&blurred, finer, plan.edge_mode);
    }
    Ok(blurred)
}

pub(crate) fn convolve_separable(
    image: &WorkingImage,
    kernel: &[f64],
    edge_mode: BlurEdgeMode,
) -> WorkingImage {
    let radius = (kernel.len() / 2).cast_signed();
    let along = |source: &WorkingImage, step: (isize, isize)| {
        let mut result = WorkingImage::transparent(source.extent());
        for (x, y) in pixels_of(source.extent()) {
            let (xi, yi) = ((x as usize).cast_signed(), (y as usize).cast_signed());
            *result.pixel_mut(x, y) = (kernel.iter().zip(-radius..))
                .map(|(&weight, offset)| {
                    source.sample(xi + offset * step.0, yi + offset * step.1, edge_mode) * weight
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

fn downsample(image: &WorkingImage, edge_mode: BlurEdgeMode) -> Result<WorkingImage, DrawError> {
    let extent = image.extent();
    let halved = PixelExtent::new(extent.width().div_ceil(2), extent.height().div_ceil(2))?;
    let along = |source: &WorkingImage, result_extent: PixelExtent, step: (isize, isize)| {
        let mut result = WorkingImage::transparent(result_extent);
        for (x, y) in pixels_of(result_extent) {
            let (xi, yi) = ((x as usize).cast_signed(), (y as usize).cast_signed());
            let base = (xi * (1 + step.0), yi * (1 + step.1));
            *result.pixel_mut(x, y) = (DOWNSAMPLE_TAPS.iter())
                .map(|&(offset, weight)| {
                    let offset = isize::from(offset);
                    source.sample(
                        base.0 + offset * step.0,
                        base.1 + offset * step.1,
                        edge_mode,
                    ) * weight
                })
                .fold(WorkingPixel::TRANSPARENT, |sum, sample| sum + sample);
        }
        result
    };
    let across = PixelExtent::new(halved.width(), extent.height())?;
    Ok(along(&along(image, across, (1, 0)), halved, (0, 1)))
}

fn upsample(image: &WorkingImage, finer: PixelExtent, edge_mode: BlurEdgeMode) -> WorkingImage {
    let source_and_weight = |destination: u32| {
        let index = (destination as usize).cast_signed();
        let near_is_after = destination.is_multiple_of(2);
        let first = (index - 1).div_euclid(2);
        let weight_after = if near_is_after {
            UPSAMPLE_NEAR_WEIGHT
        } else {
            1.0 - UPSAMPLE_NEAR_WEIGHT
        };
        (first, weight_after)
    };
    let mut result = WorkingImage::transparent(finer);
    for (x, y) in pixels_of(finer) {
        let ((x0, tx), (y0, ty)) = (source_and_weight(x), source_and_weight(y));
        let sample = |dx: isize, dy: isize| image.sample(x0 + dx, y0 + dy, edge_mode);
        *result.pixel_mut(x, y) = sample(0, 0) * ((1.0 - tx) * (1.0 - ty))
            + sample(1, 0) * (tx * (1.0 - ty))
            + sample(0, 1) * ((1.0 - tx) * ty)
            + sample(1, 1) * (tx * ty);
    }
    result
}

#[cfg(test)]
mod tests;
