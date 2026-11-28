// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurEdgeMode, BlurPyramidPlan, blur_pyramid, convolve_separable, gaussian_kernel};
use crate::DrawError;
use crate::color::WorkingPixel;
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;
use crate::scalar::PositiveScalar;

fn largest_difference(a: WorkingPixel, b: WorkingPixel) -> f64 {
    (a.channels().into_iter())
        .zip(b.channels())
        .fold(0.0_f64, |largest, (a, b)| largest.max((a - b).abs()))
}

#[test]
fn blur_pyramid_differs_from_the_separable_gaussian_by_less_than_0_022() -> Result<(), DrawError> {
    let extent = PixelExtent::new(64, 64)?;
    let mut image = WorkingImage::transparent(extent);
    image.fill(
        &PixelRange {
            columns: 16..48,
            rows: 16..48,
        },
        WorkingPixel::new([0.8, 0.4, 0.2, 1.0])?,
    );
    let sigma = PositiveScalar::new(6.0)?;
    let exact = convolve_separable(
        &image,
        &gaussian_kernel(sigma.get(), 24),
        BlurEdgeMode::Decal,
    );
    let plan = BlurPyramidPlan::plan(sigma, BlurEdgeMode::Decal, extent)?;
    assert!(plan.downsample_levels() >= 1);
    let pyramid = blur_pyramid(&image, plan)?;
    let error = (exact.pixels().iter().zip(pyramid.pixels())).fold(0.0_f64, |largest, (a, b)| {
        largest.max(largest_difference(*a, *b))
    });
    assert!(error < 0.022, "blur pyramid error {error}");
    Ok(())
}

#[test]
fn blur_pyramid_impulse_response_has_the_variance_sigma_squared_within_0_1_percent()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(256, 256)?;
    for sigma in [1.0, 3.0, 7.0, 12.0] {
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
