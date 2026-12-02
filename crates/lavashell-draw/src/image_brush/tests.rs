// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::WorkingPixel;
use crate::geometry::PixelExtent;
use crate::image::WorkingImage;
use crate::scalar::ScalarError;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
enum HalvingFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error(transparent)]
    Width(#[from] TryFromIntError),
    #[error("a single texel has no half level")]
    NoHalfLevel,
}

const ROUNDING_OF_SHARES: f64 = 1e-15;

fn halved_levels(levels: &[f64]) -> Result<Vec<f64>, HalvingFailure> {
    let pixels = (levels.iter())
        .map(|&level| WorkingPixel::new([level, level, level, 1.0]))
        .collect::<Result<Vec<_>, _>>()?;
    let row =
        WorkingImage::from_pixels(PixelExtent::new(u32::try_from(levels.len())?, 1)?, pixels)?;
    let halved = row.halved().ok_or(HalvingFailure::NoHalfLevel)??;
    Ok(halved
        .pixels()
        .iter()
        .map(|pixel| pixel.channels()[0])
        .collect())
}

fn assert_levels_near(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} != {expected:?}");
    assert!(
        (actual.iter().zip(expected))
            .all(|(actual, expected)| (actual - expected).abs() <= ROUNDING_OF_SHARES),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn a_halved_texel_averages_the_texels_under_its_footprint_by_their_covered_share()
-> Result<(), HalvingFailure> {
    assert_levels_near(&halved_levels(&[0.0, 0.5, 1.0, 0.25])?, &[0.25, 0.625]);
    assert_levels_near(&halved_levels(&[0.0, 0.75, 0.75])?, &[0.5]);
    assert_levels_near(
        &halved_levels(&[0.2, 0.2, 1.0, 0.6, 0.6])?,
        &[(0.2 + 0.2 + 0.5) / 2.5, (0.5 + 0.6 + 0.6) / 2.5],
    );
    Ok(())
}
