// SPDX-License-Identifier: GPL-3.0-only
use super::WorkingPixel;
use crate::DrawError;
use crate::scalar::{SMALLEST_F64_STEPPING_BY_ONE, ScalarError};
use half::f16;

const F64_FRACTION_BITS: u32 = f64::MANTISSA_DIGITS - 1;
const F16_FRACTION_BITS: u32 = f16::MANTISSA_DIGITS - 1;
const DROPPED_FRACTION_BITS: u32 = F64_FRACTION_BITS - F16_FRACTION_BITS;
const SMALLEST_NORMAL_F16: f64 = f16::MIN_POSITIVE.to_f64_const();
const SUBNORMAL_F16_ROUNDING: f64 =
    f16::MIN_POSITIVE_SUBNORMAL.to_f64_const() * SMALLEST_F64_STEPPING_BY_ONE;
const EXPONENT_REBIAS: u64 =
    SMALLEST_NORMAL_F16.to_bits() - (1 << (F16_FRACTION_BITS + DROPPED_FRACTION_BITS));
const LARGEST_F16: f64 = f16::MAX.to_f64_const();
const SMALLEST_MAGNITUDE_ROUNDING_TO_INFINITY: f64 =
    LARGEST_F16 + (LARGEST_F16 - f16::from_bits(f16::MAX.to_bits() - 1).to_f64_const()) / 2.0;
const SIGN_SHIFT: u32 = u64::BITS - u16::BITS;
const F16_SIGN_BIT: u64 = 1 << (u16::BITS - 1);

pub(crate) fn write_f16_texels(
    pixels: &[WorkingPixel],
    texels: &mut [[u16; 4]],
) -> Result<(), DrawError> {
    let (expected, actual) = (pixels.len(), texels.len());
    if expected != actual {
        return Err(DrawError::PixelBufferLength { expected, actual });
    }
    let channels: &[f64] = bytemuck::cast_slice(pixels);
    let mut representable = true;
    for (half, &value) in texels.as_flattened_mut().iter_mut().zip(channels) {
        *half = nearest_f16_bits(value);
        representable &= value.abs() < SMALLEST_MAGNITUDE_ROUNDING_TO_INFINITY;
    }
    if representable {
        Ok(())
    } else {
        first_unrepresentable(channels).map_or(Ok(()), |error| Err(error.into()))
    }
}

pub(super) fn first_unrepresentable(channels: &[f64]) -> Option<ScalarError> {
    let not_finite = channels.iter().find(|value| !value.is_finite());
    not_finite
        .map(|&value| ScalarError::NotFinite(value))
        .or_else(|| {
            channels
                .iter()
                .find(|value| value.abs() >= SMALLEST_MAGNITUDE_ROUNDING_TO_INFINITY)
                .map(|&value| ScalarError::HalfFloatOverflow { value })
        })
}

pub(super) fn nearest_f16_bits(value: f64) -> u16 {
    let magnitude = value.abs();
    let bits = magnitude.to_bits();
    let subnormal =
        (magnitude + SUBNORMAL_F16_ROUNDING).to_bits() - SUBNORMAL_F16_ROUNDING.to_bits();
    let odd = (bits >> DROPPED_FRACTION_BITS) & 1;
    let below_half_step = (1 << (DROPPED_FRACTION_BITS - 1)) - 1;
    let rebiased = bits.wrapping_sub(EXPONENT_REBIAS);
    let normal = rebiased.wrapping_add(below_half_step + odd) >> DROPPED_FRACTION_BITS;
    let rounded = if magnitude < SMALLEST_NORMAL_F16 {
        subnormal
    } else {
        normal
    };
    let signed = rounded | ((value.to_bits() >> SIGN_SHIFT) & F16_SIGN_BIT);
    let [low, high, ..] = signed.to_le_bytes();
    u16::from_le_bytes([low, high])
}
