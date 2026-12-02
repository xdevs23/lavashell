// SPDX-License-Identifier: GPL-3.0-only
use super::{RoundedShadow, SHADOW_REACH_SIGMAS, ShadowInterior, ShadowParameters};
use crate::DrawError;
use crate::color::WorkingColor;
use crate::geometry::{AffineTransform, CornerRadii, PixelRect, RoundedRect};
use crate::scalar::PositiveScalar;
use std::f64::consts::SQRT_2;

fn shadow_of(edges: [f64; 4], radius: f64, sigma: f64) -> Result<ShadowParameters, DrawError> {
    let [min_x, min_y, max_x, max_y] = edges;
    let shadow = RoundedShadow {
        caster: RoundedRect::new(
            PixelRect::from_edges(min_x, min_y, max_x, max_y)?,
            CornerRadii::uniform(radius)?,
        ),
        sigma: PositiveScalar::new(sigma)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 255),
        interior: ShadowInterior::Drawn,
    };
    Ok(ShadowParameters::lowered(&shadow, AffineTransform::IDENTITY)?.0)
}

#[test]
fn rounded_shadow_at_radius_100_sigmas_is_one_inside_half_on_the_edge_and_zero_outside()
-> Result<(), DrawError> {
    let shadow = shadow_of([20.0, 20.0, 140.0, 140.0], 50.0, 0.5)?;
    let center = shadow.density_at(80.0, 80.0);
    assert!((center - 1.0).abs() < 1e-5, "center {center}");
    let edge = shadow.density_at(20.0, 80.0);
    assert!((edge - 0.5).abs() < 1e-3, "edge {edge}");
    let on_arc = 70.0 - 50.0 * std::f64::consts::FRAC_1_SQRT_2;
    let arc = shadow.density_at(on_arc, on_arc);
    assert!((arc - 0.5).abs() < 0.02, "arc {arc}");
    let outside = shadow.density_at(20.0, 20.0);
    assert!(outside < 1e-6, "outside {outside}");
    Ok(())
}

#[test]
fn rounded_shadow_on_a_corner_row_keeps_one_minus_both_edge_tails_within_1e_9()
-> Result<(), DrawError> {
    let sigma = 4.0;
    let shadow = shadow_of([0.0, 0.0, 200.0, 20.0], 10.0, sigma)?;
    let tail = 0.5 * libm::erfc(10.0 / (SQRT_2 * sigma));
    let density = shadow.density_at(100.0, 10.0);
    assert!(
        (density - (1.0 - 2.0 * tail)).abs() < 1e-9,
        "density {density}, tail {tail}"
    );
    Ok(())
}

#[test]
fn rounded_shadow_with_sigma_of_a_thousandth_pixel_covers_a_half_covered_pixel_by_half_within_1e_5()
-> Result<(), DrawError> {
    let shadow = shadow_of([10.5, 10.0, 90.0, 90.0], 8.0, 1e-3)?;
    let density = shadow.density_over_pixel(PixelRect::pixel(10, 50));
    assert!((density - 0.5).abs() < 1e-5, "density {density}");
    Ok(())
}

#[test]
fn rounded_shadow_with_a_reach_below_the_ulp_of_its_row_keeps_its_caster_within_1e_5()
-> Result<(), DrawError> {
    let shadow = shadow_of([10.5, 1000.0, 90.0, 1080.0], 8.0, 1e-15)?;
    let inside = shadow.density_over_pixel(PixelRect::pixel(50, 1040));
    assert!((inside - 1.0).abs() < 1e-5, "inside {inside}");
    let half_covered = shadow.density_over_pixel(PixelRect::pixel(10, 1040));
    assert!(
        (half_covered - 0.5).abs() < 1e-5,
        "half covered {half_covered}"
    );
    Ok(())
}

#[test]
fn rounded_shadow_with_a_sigma_too_fine_for_f64_covers_pixels_like_its_sharp_caster()
-> Result<(), DrawError> {
    for sigma in [1e-40, f64::MIN_POSITIVE / 2.0, 5e-324] {
        let shadow = shadow_of([10.5, 10.0, 90.0, 90.0], 8.0, sigma)?;
        let over_pixels = [(50, 50), (10, 50), (5, 50), (50, 9)]
            .map(|(x, y)| shadow.density_over_pixel(PixelRect::pixel(x, y)));
        assert_eq!(over_pixels, [1.0, 0.5, 0.0, 0.0], "sigma {sigma}");
        let both_tails_cut_at_reach = libm::erfc(SHADOW_REACH_SIGMAS / SQRT_2);
        for (x, y) in [(10.5, 50.0), (50.0, 10.0)] {
            let on_edge = shadow.density_at(x, y);
            assert!(
                (on_edge - 0.5).abs() <= both_tails_cut_at_reach,
                "sigma {sigma}, on edge at ({x}, {y}): {on_edge}"
            );
        }
    }
    Ok(())
}
