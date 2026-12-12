// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BlurEdgeMode, BlurPyramidPlan, DOWNSAMPLE4_CENTER, box4_phase_variance_swing,
    box4_step_phase_variance, downsample4_variance, upsample4_variance,
};
use crate::DrawError;
use crate::geometry::PixelExtent;
use crate::scalar::{PositiveScalar, whole_number_at_or_below};

fn whole_pixels_from(value: f64) -> Result<u32, DrawError> {
    whole_number_at_or_below(libm::ceil(value), u32::MAX).ok_or(DrawError::GeometryOverflow)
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
    assert!((downsample4_variance() - 1.25).abs() < 1e-12);
    assert!((upsample4_variance() - 2.75).abs() < 1e-12);
    let step_variances = [0, 1, 2, 3].map(box4_step_phase_variance);
    for (observed, expected) in step_variances.into_iter().zip([1.5, 4.5, 5.5, 4.5]) {
        assert!((observed - expected).abs() < 1e-12);
    }
    assert!((box4_phase_variance_swing() - 3.5).abs() < 1e-12);
}

#[test]
fn bilinear_downsample_taps_pair_adjacent_taps_with_equal_half_weights() {
    for (taps, paired, expected_offsets) in [
        (
            BlurPyramidPlan::downsample_taps(),
            BlurPyramidPlan::downsample_bilinear_taps(),
            [0.25, 1.75],
        ),
        (
            BlurPyramidPlan::downsample4_taps(),
            BlurPyramidPlan::downsample4_bilinear_taps(),
            [1.0, 3.0],
        ),
    ] {
        assert_eq!(taps[1].0, taps[0].0 + 1);
        assert_eq!(taps[3].0, taps[2].0 + 1);
        let [(lo_offset, lo_weight), (hi_offset, hi_weight)] = paired;
        assert!((lo_weight - 0.5).abs() < 1e-12);
        assert!((hi_weight - 0.5).abs() < 1e-12);
        assert!((lo_offset - expected_offsets[0]).abs() < 1e-12);
        assert!((hi_offset - expected_offsets[1]).abs() < 1e-12);
    }
}

#[test]
fn blur_pyramid_plan_takes_four_x_steps_once_2d_phase_variance_ripple_stays_within_one_8_bit_step()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(4096, 4096)?;
    let four_x_at = |sigma: f64| -> Result<u32, DrawError> {
        Ok(
            BlurPyramidPlan::plan(PositiveScalar::new(sigma)?, BlurEdgeMode::Decal, extent)?
                .four_x_levels(),
        )
    };
    let switches = [
        (13.601, 13.603, 0, 1),
        (54.408, 54.410, 1, 2),
        (217.635, 217.637, 2, 3),
    ];
    for (below, above, expected_below, expected_above) in switches {
        assert_eq!(four_x_at(below)?, expected_below);
        assert_eq!(four_x_at(above)?, expected_above);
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
        (1.5 + 6.0 + 24.0 + 96.0, (0, 2), (0, 3)),
        (4.0 + 24.0 + 96.0 + 384.0, (1, 1), (1, 2)),
        (4.0 + 24.0 + 96.0 + 384.0 + 1536.0, (1, 2), (1, 3)),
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
        PositiveScalar::new(240.0)?,
        BlurEdgeMode::Decal,
        PixelExtent::new(64, 64)?,
    )?;
    let coarsest_area = libm::pow(4.0, 6.0);
    let pyramid_variance = 4.0 * (1.0 + 16.0 + 256.0);
    let residual_variance = (240.0 * 240.0 - pyramid_variance) / coarsest_area;
    assert_eq!(plan.four_x_levels(), 3);
    assert_eq!(plan.two_x_levels(), 0);
    assert_eq!(plan.downsample_levels(), 6);
    assert_eq!(
        plan.residual_radius(),
        whole_pixels_from(3.5 * libm::sqrt(residual_variance))?
    );
    Ok(())
}
