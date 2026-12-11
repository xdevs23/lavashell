// SPDX-License-Identifier: GPL-3.0-only
use super::{RoundedShadow, SHADOW_REACH_SIGMAS, ShadowInterior, ShadowParameters};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::color::{LinearRec2020, WorkingColor, linear_to_srgb};
use crate::geometry::{AffineTransform, CornerRadii, PixelExtent, PixelRect, RoundedRect};
use crate::planner::FramePlanner;
use crate::primitive::PrimitiveShape;
use crate::scalar::{PositiveScalar, UnitInterval};
use crate::scene::{FrameSession, Group};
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
    Ok(ShadowParameters::lowered(&shadow, AffineTransform::IDENTITY, BlendMode::SrcOver)?.0)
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

#[test]
fn derived_shadow_reach_stays_within_a_quarter_srgb_step_and_keeps_hdr_at_full_reach()
-> Result<(), DrawError> {
    let caster = RoundedRect::new(
        PixelRect::from_edges(0.0, 0.0, 200.0, 100.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let sigma = PositiveScalar::new(56.0)?;
    let transparent = RoundedShadow {
        caster,
        sigma,
        color: WorkingColor::TRANSPARENT,
        interior: ShadowInterior::Drawn,
    };
    assert_eq!(transparent.reach(BlendMode::SrcOver), 0.0);

    let dark_ui = RoundedShadow {
        caster,
        sigma,
        color: WorkingColor::new(LinearRec2020::BLACK, UnitInterval::new(0.36)?),
        interior: ShadowInterior::Cut,
    };
    let dark_sigmas = dark_ui.reach(BlendMode::SrcOver) / sigma.get();
    assert!(
        dark_sigmas > 2.5 && dark_sigmas < 3.0,
        "dark sigmas {dark_sigmas}"
    );

    let bright_glow = RoundedShadow {
        caster,
        sigma,
        color: WorkingColor::from_srgb_u8(255, 255, 255, 255),
        interior: ShadowInterior::Drawn,
    };
    let glow_sigmas = bright_glow.reach(BlendMode::SrcOver) / sigma.get();
    assert!(
        glow_sigmas > 3.7 && glow_sigmas < 3.9,
        "glow sigmas {glow_sigmas}"
    );

    let hdr = RoundedShadow {
        caster,
        sigma,
        color: WorkingColor::new(LinearRec2020::new(2.0, 1.0, 0.5)?, UnitInterval::ONE),
        interior: ShadowInterior::Drawn,
    };
    assert_eq!(
        hdr.reach(BlendMode::SrcOver),
        sigma.get() * SHADOW_REACH_SIGMAS
    );

    let quarter_lsb = 0.25 / f64::from(u8::MAX);
    for shadow in [dark_ui, bright_glow] {
        let [red, green, blue, alpha] = shadow
            .color
            .to_srgb_premultiplied()
            .ok_or(DrawError::GeometryOverflow)?;
        let tail_density =
            0.5 * libm::erfc((shadow.reach(BlendMode::SrcOver) / sigma.get()) / SQRT_2);
        assert!(alpha * tail_density <= quarter_lsb + 1e-12);
        for background in [0.0, 0.003_130_8, 0.2, 0.5, 1.0] {
            for channel in [red, green, blue] {
                let blended = channel * tail_density + background * (1.0 - alpha * tail_density);
                let delta = (linear_to_srgb(blended) - linear_to_srgb(background)).abs();
                assert!(
                    delta <= quarter_lsb + 1e-12,
                    "delta {delta} exceeded quarter lsb {quarter_lsb} over background {background}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn non_src_over_blends_and_groups_keep_full_shadow_reach() -> Result<(), DrawError> {
    let caster = RoundedRect::new(
        PixelRect::from_edges(40.0, 40.0, 160.0, 120.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let sigma = PositiveScalar::new(12.0)?;
    let shadow = RoundedShadow {
        caster,
        sigma,
        color: WorkingColor::new(LinearRec2020::BLACK, UnitInterval::ONE),
        interior: ShadowInterior::Drawn,
    };
    let full_reach = sigma.get() * SHADOW_REACH_SIGMAS;
    assert!(shadow.reach(BlendMode::SrcOver) < full_reach);
    assert_eq!(shadow.reach(BlendMode::DstOut), full_reach);
    assert_eq!(shadow.reach(BlendMode::Color), full_reach);

    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(320, 320)?);
    let dst_out = Group {
        blend: BlendMode::DstOut,
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let nested_src_over = Group::with_opacity(UnitInterval::new(0.8)?);
    draft.draw(|leaf| {
        leaf.rounded_shadow(shadow);
        leaf.grouped(dst_out.clone(), |cut| {
            cut.rounded_shadow(shadow);
            cut.grouped(nested_src_over, |nested| {
                nested.rounded_shadow(shadow);
            });
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let reaches: Vec<f64> = plan
        .ops()
        .iter()
        .filter_map(|op| match op.shape() {
            PrimitiveShape::Shadow { params, .. } => Some(params.reach()),
            _ => None,
        })
        .collect();
    assert_eq!(
        reaches,
        [shadow.reach(BlendMode::SrcOver), full_reach, full_reach]
    );
    Ok(())
}
