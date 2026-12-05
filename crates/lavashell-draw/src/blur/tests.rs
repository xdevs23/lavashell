// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurEdgeMode, BlurPyramidPlan};
use crate::DrawError;
use crate::geometry::PixelExtent;
use crate::scalar::{PositiveScalar, whole_number_at_or_below};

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
