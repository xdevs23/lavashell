// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{PixelExtent, PixelRange, PixelRect};
use crate::scalar::{NonNegativeScalar, PositiveScalar, whole_number_at_or_below};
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
        .grown(NonNegativeScalar::new(self.reach())?)?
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

fn gaussian_kernel(sigma: f64, radius: u32) -> Vec<f64> {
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

#[cfg(test)]
mod tests;
