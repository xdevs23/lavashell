// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BlurEdgeMode, BlurPyramidPlan, DOWNSAMPLE4_CENTER, downsample4_variance, upsample4_variance,
};
use crate::DrawError;
use crate::geometry::PixelExtent;
use crate::scalar::{PositiveScalar, whole_number_at_or_below};

fn whole_pixels_from(value: f64) -> Result<u32, DrawError> {
    whole_number_at_or_below(libm::ceil(value), u32::MAX).ok_or(DrawError::GeometryOverflow)
}

fn variance_for_four_x_step(step: u32) -> f64 {
    (0..=step + 1)
        .map(|added| 5.5 * libm::pow(16.0, f64::from(added)))
        .sum()
}

#[test]
fn downsample4_taps_form_a_symmetric_partition_of_unity_with_exact_variance() {
    let taps = BlurPyramidPlan::downsample4_taps();
    let total: f64 = taps.iter().map(|&(_, weight)| weight).sum();
    assert!((total - 1.0).abs() < 1e-12);
    let mean: f64 = taps
        .iter()
        .map(|&(offset, weight)| f64::from(offset) * weight)
        .sum();
    assert!((mean - DOWNSAMPLE4_CENTER).abs() < 1e-12);
    for phase in 0..4_i8 {
        let phase_sum: f64 = taps
            .iter()
            .filter(|&&(offset, _)| offset.rem_euclid(4) == phase)
            .map(|&(_, weight)| weight)
            .sum();
        assert!((phase_sum - 0.25).abs() < 1e-12, "phase {phase}");
    }
    assert!((downsample4_variance() - 2.75).abs() < 1e-12);
    assert!((upsample4_variance() - 2.75).abs() < 1e-12);
}

#[test]
fn blur_pyramid_plan_takes_four_x_steps_while_the_residual_keeps_the_next_four_x_variance()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(4096, 4096)?;
    let four_x_at = |sigma: f64| -> Result<u32, DrawError> {
        Ok(
            BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?
                .four_x_levels(),
        )
    };
    for step in 0..=2_u32 {
        let switch = libm::sqrt(variance_for_four_x_step(step));
        assert_eq!(four_x_at(switch * (1.0 - 1e-9))?, step);
        assert_eq!(four_x_at(switch * (1.0 + 1e-9))?, step + 1);
    }
    Ok(())
}

#[test]
fn blur_pyramid_plan_takes_two_x_steps_while_the_residual_keeps_the_next_two_x_variance()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(4096, 4096)?;
    let levels_at = |sigma: f64| -> Result<(u32, u32), DrawError> {
        let plan = BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?;
        Ok((plan.four_x_levels(), plan.two_x_levels()))
    };
    let switches = [
        (1.5 + 6.0, (0, 0), (0, 1)),
        (1.5 + 6.0 + 24.0, (0, 1), (0, 2)),
        (5.5 + 24.0 + 96.0, (1, 0), (1, 1)),
        (5.5 + 24.0 + 96.0 + 384.0, (1, 1), (1, 2)),
        (5.5 + 88.0 + 384.0 + 1536.0, (2, 0), (2, 1)),
    ];
    for (variance, expected_below, expected_above) in switches {
        let switch = libm::sqrt(variance);
        assert_eq!(levels_at(switch * (1.0 - 1e-9))?, expected_below);
        assert_eq!(levels_at(switch * (1.0 + 1e-9))?, expected_above);
    }
    let sigma_56 = BlurPyramidPlan::plan(
        PositiveScalar::new(56.0)?,
        BlurEdgeMode::Clamp,
        PixelExtent::new(1440, 413)?,
    )?;
    assert_eq!(sigma_56.four_x_levels(), 2);
    assert_eq!(sigma_56.two_x_levels(), 1);
    assert_eq!(sigma_56.downsample_levels(), 5);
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
    let pyramid_variance = 5.5 * (1.0 + 16.0 + 256.0);
    let residual_variance = (200.0 * 200.0 - pyramid_variance) / coarsest_area;
    assert_eq!(plan.four_x_levels(), 3);
    assert_eq!(plan.two_x_levels(), 0);
    assert_eq!(plan.downsample_levels(), 6);
    assert_eq!(
        plan.residual_radius(),
        whole_pixels_from(3.5 * libm::sqrt(residual_variance))?
    );
    Ok(())
}
