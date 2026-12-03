// SPDX-License-Identifier: GPL-3.0-only
use super::{ReferenceTestFailure, root_image, rounded};
use crate::half_float::HalfFloatRounding;
use crate::{ReferenceBackend, ReferencePrecision};
use half::f16;
use lavashell_draw::{
    CanvasBackend, CornerRadii, DrawError, FramePlanner, FrameSession, HostTarget,
    OutputColorSpace, Paint, PixelExtent, ReadbackRequest, ScalarError, UnitInterval, WorkingColor,
    WorkingPixel,
};

const COVERED_BELOW_ONE: f64 = 1.0e-9;
const HALF_STEP_BELOW_ONE: f64 = 1.0 / 2048.0;
const SAMPLES: [f64; 10] = [
    0.0,
    0.1,
    -0.1,
    0.5,
    0.999_999_999,
    -0.999_999_999,
    3.0e-8,
    1.0e-5,
    1234.567,
    65519.0,
];

fn quantized(value: f64, rounding: HalfFloatRounding) -> Result<f64, DrawError> {
    let pixel = WorkingPixel::new([value, 0.0, 0.0, 0.0])?;
    Ok(rounding.quantize_pixel(pixel)?.channels()[0])
}

fn step_away_from_zero(half: f64) -> f64 {
    let magnitude = f16::from_f64(half.abs());
    let further = f16::from_bits(magnitude.to_bits() + 1).to_f64();
    further.copysign(half)
}

#[test]
fn rounding_to_the_nearest_half_matches_the_ties_to_even_conversion() -> Result<(), DrawError> {
    for value in SAMPLES {
        assert_eq!(
            quantized(value, HalfFloatRounding::NearestEven)?,
            f16::from_f64(value).to_f64(),
            "{value}"
        );
    }
    Ok(())
}

#[test]
fn rounding_toward_zero_keeps_the_largest_half_not_beyond_the_value() -> Result<(), DrawError> {
    for value in SAMPLES {
        let half = quantized(value, HalfFloatRounding::TowardZero)?;
        assert!(half.abs() <= value.abs(), "{value} became {half}");
        assert!(
            half == 0.0 || half.signum() == value.signum(),
            "{value} became {half}"
        );
        assert!(
            step_away_from_zero(half).abs() > value.abs(),
            "{value} became {half}, a half below the largest one inside it"
        );
    }
    Ok(())
}

#[test]
fn rounding_toward_zero_leaves_a_coverage_just_below_one_a_half_step_below_it()
-> Result<(), DrawError> {
    let almost = UnitInterval::new(1.0 - COVERED_BELOW_ONE)?;
    assert_eq!(
        HalfFloatRounding::TowardZero
            .quantize_coverage(almost)?
            .get(),
        1.0 - HALF_STEP_BELOW_ONE
    );
    assert_eq!(
        HalfFloatRounding::NearestEven
            .quantize_coverage(almost)?
            .get(),
        1.0
    );
    Ok(())
}

#[test]
fn rounding_toward_zero_refuses_a_channel_beyond_the_largest_half() -> Result<(), ScalarError> {
    let pixel = WorkingPixel::new([0.5, 65520.0, 0.25, 1.0])?;
    let refused = HalfFloatRounding::TowardZero.quantize_pixel(pixel);
    assert!(
        matches!(refused, Err(ScalarError::HalfFloatOverflow { value }) if value.to_bits() == 65520.0_f64.to_bits()),
        "{refused:?}"
    );
    Ok(())
}

fn black_over_white_just_short_of_one_pixel(
    precision: ReferencePrecision,
) -> Result<WorkingPixel, ReferenceTestFailure> {
    let extent = PixelExtent::new(2, 1)?;
    let almost = rounded(
        [0.0, 0.0, 1.0 - COVERED_BELOW_ONE, 1.0],
        CornerRadii::uniform(0.0)?,
    )?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(255, 255, 255, 255));
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(
            almost,
            Paint::solid(WorkingColor::from_srgb_u8(0, 0, 0, 255)),
        );
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut backend = ReferenceBackend::new(precision);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _drawn_frame = backend.execute_plan(&mut target, &plan, ReadbackRequest::None)?;
    Ok(root_image(&backend)?.pixel(0, 0))
}

#[test]
fn coverage_just_below_one_leaks_a_half_step_of_the_background_only_when_rounded_toward_zero()
-> Result<(), ReferenceTestFailure> {
    let exact = black_over_white_just_short_of_one_pixel(ReferencePrecision::ExactF64)?;
    let nearest = black_over_white_just_short_of_one_pixel(ReferencePrecision::WorkingRgba16F)?;
    let toward_zero =
        black_over_white_just_short_of_one_pixel(ReferencePrecision::WorkingRgba16FTowardZero)?;
    for channel in exact.color_channels() {
        assert!(
            (channel - COVERED_BELOW_ONE).abs() < COVERED_BELOW_ONE / 1024.0,
            "{channel}"
        );
    }
    assert_eq!(nearest.channels(), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(
        toward_zero.channels(),
        [
            HALF_STEP_BELOW_ONE,
            HALF_STEP_BELOW_ONE,
            HALF_STEP_BELOW_ONE,
            1.0
        ]
    );
    Ok(())
}
