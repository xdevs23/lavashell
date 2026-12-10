// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::color::{HuePath, LinearRec2020, WorkingColor};
use crate::geometry::VectorPoint;
use crate::gradient::{GradientExtend, GradientKind, GradientSpec};
use crate::scalar::UnitInterval;

fn two_stops() -> Result<GradientStops, DrawError> {
    GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 30, 220),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(30, 140, 250, 180),
        )],
    )
}

#[test]
fn identical_stop_palettes_produce_one_ramp_key_and_distinct_spaces_differ() -> Result<(), DrawError>
{
    let stops = two_stops()?;
    let first = RampMaskSpec::of(&stops, InterpolationSpace::Oklab);
    let second = RampMaskSpec::of(&stops, InterpolationSpace::Oklab);
    let srgb = RampMaskSpec::of(&stops, InterpolationSpace::Srgb);
    assert!(first.is_some());
    assert_eq!(
        first.as_ref().map(RampMaskSpec::key),
        second.as_ref().map(RampMaskSpec::key)
    );
    assert_ne!(
        first.as_ref().map(RampMaskSpec::key),
        srgb.as_ref().map(RampMaskSpec::key)
    );
    Ok(())
}

#[test]
fn single_stop_hard_stop_narrow_gap_kink_and_hdr_overshoot_are_rejected() -> Result<(), DrawError> {
    let single = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(20, 40, 60, 255),
        ),
        Vec::new(),
    )?;
    assert!(RampMaskSpec::of(&single, InterpolationSpace::LinearRec2020).is_none());

    let red = WorkingColor::from_srgb_u8(255, 0, 0, 255);
    let yellow = WorkingColor::from_srgb_u8(245, 210, 60, 200);
    let blue = WorkingColor::from_srgb_u8(0, 0, 255, 255);

    let hard_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, red),
        vec![
            GradientStop::new(UnitInterval::new(0.5)?, red),
            GradientStop::new(UnitInterval::new(0.5)?, blue),
            GradientStop::new(UnitInterval::ONE, blue),
        ],
    )?;
    let Some(hard_ramp) = RampMaskSpec::of(&hard_stops, InterpolationSpace::LinearRec2020) else {
        return Err(DrawError::GeometryOverflow);
    };
    assert!(hard_ramp.rasterize()?.is_none());

    let narrow_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, red),
        vec![
            GradientStop::new(UnitInterval::new(0.5)?, red),
            GradientStop::new(UnitInterval::new(0.51)?, blue),
            GradientStop::new(UnitInterval::ONE, blue),
        ],
    )?;
    let Some(narrow_ramp) = RampMaskSpec::of(&narrow_stops, InterpolationSpace::LinearRec2020)
    else {
        return Err(DrawError::GeometryOverflow);
    };
    assert!(narrow_ramp.rasterize()?.is_none());

    let kinked_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, red),
        vec![
            GradientStop::new(UnitInterval::new(0.45)?, yellow),
            GradientStop::new(UnitInterval::ONE, blue),
        ],
    )?;
    let Some(kinked_ramp) = RampMaskSpec::of(&kinked_stops, InterpolationSpace::Srgb) else {
        return Err(DrawError::GeometryOverflow);
    };
    assert!(kinked_ramp.rasterize()?.is_none());

    let bright_hdr = WorkingColor::new(LinearRec2020::new(60_000.0, 0.0, 0.0)?, UnitInterval::ONE);
    let opposite_hdr =
        WorkingColor::new(LinearRec2020::new(0.0, 60_000.0, 0.0)?, UnitInterval::ONE);
    let overshoot_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, bright_hdr),
        vec![GradientStop::new(UnitInterval::ONE, opposite_hdr)],
    )?;
    let Some(overshoot_ramp) =
        RampMaskSpec::of(&overshoot_stops, InterpolationSpace::Oklch(HuePath::Longer))
    else {
        return Err(DrawError::GeometryOverflow);
    };
    assert!(overshoot_ramp.rasterize()?.is_none());
    Ok(())
}

#[test]
fn rasterized_ramp_matches_gradient_evaluation_across_all_interpolation_spaces()
-> Result<(), DrawError> {
    let stops = two_stops()?;
    for space in InterpolationSpace::ALL {
        let spec = GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(0.0, 0.0)?,
                end: VectorPoint::new(255.0, 0.0)?,
            },
            stops.clone(),
            GradientExtend::Clamp,
            space,
        )?;
        let Some(ramp) = RampMaskSpec::of(spec.stops(), spec.interpolation()) else {
            return Err(DrawError::GeometryOverflow);
        };
        let Some(mask) = ramp.rasterize()? else {
            return Err(DrawError::GeometryOverflow);
        };
        assert_eq!(mask.extent(), PixelExtent::new(RAMP_SAMPLES, 1)?);
        assert!(matches!(mask.pixels(), GlyphMaskPixels::Rgba16F(_)));
        for sample in [0_u32, 31, 127, 128, 255] {
            let expected = spec.evaluate_at(f64::from(sample), 0.0).channels();
            let actual = mask.channel_coverage(sample, 0);
            assert!(actual.is_some());
            if let Some(actual) = actual {
                for (expected, actual) in expected.into_iter().zip(actual) {
                    assert!(
                        (expected - actual).abs() <= 1e-3,
                        "space={space:?} sample={sample} expected={expected} actual={actual}"
                    );
                }
            }
        }
    }
    Ok(())
}
