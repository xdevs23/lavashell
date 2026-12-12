// SPDX-License-Identifier: GPL-3.0-only
use super::blur_pyramid;
use lavashell_draw::{
    BlurEdgeMode, BlurPyramidPlan, DrawError, PixelExtent, PixelRange, PositiveScalar,
    WorkingImage, WorkingPixel, whole_number_at_or_below,
};

fn largest_difference(a: WorkingPixel, b: WorkingPixel) -> f64 {
    (a.channels().into_iter())
        .zip(b.channels())
        .fold(0.0_f64, |largest, (a, b)| largest.max((a - b).abs()))
}

fn sigmas_around_level_switches() -> impl Iterator<Item = (f64, f64)> {
    [
        1.5 + 6.0,
        1.5 + 6.0 + 24.0,
        1.5 + 6.0 + 24.0 + 96.0,
        14.0 * 14.0,
        4.0 + 24.0 + 96.0 + 384.0,
    ]
    .into_iter()
    .map(|variance| {
        let switch = libm::sqrt(variance);
        (switch * (1.0 - 1e-9), switch * (1.0 + 1e-9))
    })
}

fn whole_pixels_from(value: f64) -> Result<u32, DrawError> {
    whole_number_at_or_below(libm::ceil(value), u32::MAX).ok_or(DrawError::GeometryOverflow)
}

fn sampled_gaussian(sigma: f64, radius: u32) -> Vec<f64> {
    let weights: Vec<f64> = (0..=2 * radius)
        .map(|tap| f64::from(tap) - f64::from(radius))
        .map(|offset| libm::exp(-(offset * offset) / (2.0 * sigma * sigma)))
        .collect();
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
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
    let kernel = sampled_gaussian(sigma, radius);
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
fn blur_pyramid_differs_from_the_separable_gaussian_by_less_than_0_004() -> Result<(), DrawError> {
    let sigmas = sigmas_around_level_switches()
        .map(|(_below, above)| above)
        .chain([6.0, 24.0, 48.0, 56.0, 84.0]);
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
        let plan = BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?;
        let phases = 4_u32.pow(plan.four_x_levels());
        let mut mean_offset_sum = 0.0;
        let mut variance_sum = 0.0;
        for phase in 0..phases {
            let mut image = WorkingImage::transparent(extent);
            let origin = 128 + phase;
            *image.pixel_mut(origin, 128) = WorkingPixel::new([1.0; 4])?;
            let blurred = blur_pyramid(&image, plan)?;
            let weights =
                || (0..256).map(|x| (0..256).map(|y| blurred.pixel(x, y).alpha()).sum::<f64>());
            let total: f64 = weights().sum();
            let origin = f64::from(origin);
            let mean_offset = (0_u32..)
                .zip(weights())
                .map(|(x, weight)| (f64::from(x) - origin) * weight)
                .sum::<f64>()
                / total;
            let second_moment = (0_u32..)
                .zip(weights())
                .map(|(x, weight)| (f64::from(x) - origin).powi(2) * weight)
                .sum::<f64>()
                / total;
            mean_offset_sum += mean_offset;
            variance_sum += second_moment;
        }
        let average_mean_offset = mean_offset_sum / f64::from(phases);
        assert!(
            average_mean_offset.abs() < 1e-12,
            "sigma {sigma}: average mean offset {average_mean_offset}"
        );
        let average_variance = variance_sum / f64::from(phases);
        let relative = (average_variance / (sigma * sigma) - 1.0).abs();
        assert!(
            relative < 1e-3,
            "sigma {sigma}: variance {average_variance}, relative error {relative}"
        );
    }
    Ok(())
}
