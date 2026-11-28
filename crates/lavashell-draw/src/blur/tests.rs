// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurEdgeMode, BlurPyramidPlan, blur_pyramid, gaussian_kernel};
use crate::DrawError;
use crate::color::WorkingPixel;
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;
use crate::scalar::{PositiveScalar, whole_number_at_or_below};

fn largest_difference(a: WorkingPixel, b: WorkingPixel) -> f64 {
    (a.channels().into_iter())
        .zip(b.channels())
        .fold(0.0_f64, |largest, (a, b)| largest.max((a - b).abs()))
}

fn variance_at_which_level_is_taken(level: u32) -> f64 {
    (0..=level + 1)
        .map(|added| 1.5 * libm::pow(4.0, f64::from(added)))
        .sum()
}

fn sigmas_around_level_switches() -> impl Iterator<Item = (f64, f64)> {
    (0..=3).map(|level| {
        let switch = libm::sqrt(variance_at_which_level_is_taken(level));
        (switch * (1.0 - 1e-9), switch * (1.0 + 1e-9))
    })
}

fn whole_pixels_from(value: f64) -> Result<u32, DrawError> {
    whole_number_at_or_below(libm::ceil(value), u32::MAX).ok_or(DrawError::GeometryOverflow)
}

fn difference_from_the_separable_gaussian_on_a_square(sigma: f64) -> Result<f64, DrawError> {
    let margin = whole_pixels_from(sigma * 8.0 / 3.0)?;
    let extent = PixelExtent::new(4 * margin, 4 * margin)?;
    let square = margin..3 * margin;
    let colour = WorkingPixel::new([0.8, 0.4, 0.2, 1.0])?;
    let mut image = WorkingImage::transparent(extent);
    image.fill(
        &PixelRange {
            columns: square.clone(),
            rows: square.clone(),
        },
        colour,
    );
    let plan = BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?;
    let pyramid = &blur_pyramid(&image, plan)?;
    let radius = whole_pixels_from(4.0 * sigma)?;
    let kernel = gaussian_kernel(sigma, radius);
    let share_of_the_square = |position: u32| -> f64 {
        (square.clone())
            .filter_map(|covered| {
                usize::try_from(i64::from(position) - i64::from(covered) + i64::from(radius)).ok()
            })
            .filter_map(|tap| kernel.get(tap))
            .sum()
    };
    let shares: Vec<f64> = (0..extent.width()).map(share_of_the_square).collect();
    Ok((0_u32..)
        .zip(&shares)
        .flat_map(|(y, &share_y)| {
            (0_u32..).zip(&shares).map(move |(x, &share_x)| {
                largest_difference(pyramid.pixel(x, y), colour * (share_x * share_y))
            })
        })
        .fold(0.0, f64::max))
}

#[test]
fn blur_pyramid_plan_takes_a_level_only_while_the_residual_keeps_the_next_levels_variance()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(4096, 4096)?;
    let levels_at = |sigma: f64| -> Result<u32, DrawError> {
        Ok(
            BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?
                .downsample_levels(),
        )
    };
    for (level, (below, above)) in (0..).zip(sigmas_around_level_switches()) {
        assert_eq!(levels_at(below)?, level, "sigma {below}");
        assert_eq!(levels_at(above)?, level + 1, "sigma {above}");
    }
    Ok(())
}

#[test]
fn blur_pyramid_plan_stops_at_the_extents_last_level_and_gives_the_rest_to_an_uncapped_residual()
-> Result<(), DrawError> {
    let plan = BlurPyramidPlan::plan(
        PositiveScalar::new(200.0)?,
        BlurEdgeMode::Decal,
        PixelExtent::new(64, 64)?,
    )?;
    let coarsest_area = libm::pow(4.0, 6.0);
    let residual_variance = (200.0 * 200.0 - 0.5 * (coarsest_area - 1.0)) / coarsest_area;
    assert_eq!(plan.downsample_levels(), 6);
    assert_eq!(
        plan.residual_radius(),
        whole_pixels_from(3.5 * libm::sqrt(residual_variance))?
    );
    Ok(())
}

#[test]
fn blur_pyramid_differs_from_the_separable_gaussian_by_less_than_0_004() -> Result<(), DrawError> {
    let sigmas = sigmas_around_level_switches()
        .map(|(_below, above)| above)
        .chain([6.0, 48.0]);
    for sigma in sigmas {
        let error = difference_from_the_separable_gaussian_on_a_square(sigma)?;
        assert!(error < 0.004, "sigma {sigma}: blur pyramid error {error}");
    }
    Ok(())
}

#[test]
fn blur_pyramid_at_sigma_6_differs_from_the_separable_gaussian_by_less_than_0_002()
-> Result<(), DrawError> {
    let error = difference_from_the_separable_gaussian_on_a_square(6.0)?;
    assert!(error < 0.002, "blur pyramid error {error}");
    Ok(())
}

#[test]
fn blur_pyramid_impulse_response_has_the_variance_sigma_squared_within_0_1_percent()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(256, 256)?;
    let sigmas = sigmas_around_level_switches()
        .flat_map(<[f64; 2]>::from)
        .chain([1.0, 3.0, 7.0, 12.0]);
    for sigma in sigmas {
        let mut image = WorkingImage::transparent(extent);
        *image.pixel_mut(128, 128) = WorkingPixel::new([1.0; 4])?;
        let plan = BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?;
        let blurred = blur_pyramid(&image, plan)?;
        let weights =
            || (0..256).map(|x| (0..256).map(|y| blurred.pixel(x, y).alpha()).sum::<f64>());
        let total: f64 = weights().sum();
        let mean = (0_u32..)
            .zip(weights())
            .map(|(x, weight)| f64::from(x) * weight)
            .sum::<f64>()
            / total;
        let variance = (0_u32..)
            .zip(weights())
            .map(|(x, weight)| (f64::from(x) - mean).powi(2) * weight)
            .sum::<f64>()
            / total;
        let relative = (variance / (sigma * sigma) - 1.0).abs();
        assert!(
            relative < 1e-3,
            "sigma {sigma}: variance {variance}, relative error {relative}"
        );
    }
    Ok(())
}
