// SPDX-License-Identifier: GPL-3.0-only
use super::WorkingImage;
use crate::DrawError;
use crate::color::WorkingPixel;
use crate::geometry::PixelExtent;
use crate::scalar::ScalarError;
use half::f16;
use std::cmp::Ordering;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
enum ImageTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error("the test row is wider than an extent can be")]
    Width(#[from] TryFromIntError),
}

fn row_of(channels: &[f64]) -> Result<WorkingImage, ImageTestFailure> {
    let pixels: Vec<_> = (channels.chunks(4))
        .map(|chunk| {
            let mut pixel = [0.0; 4];
            pixel[..chunk.len()].copy_from_slice(chunk);
            WorkingPixel::from_channels(pixel)
        })
        .collect();
    let width = u32::try_from(pixels.len())?;
    Ok(WorkingImage::from_pixels(
        PixelExtent::new(width, 1)?,
        pixels,
    )?)
}

fn f16_texels(image: &WorkingImage) -> Result<Vec<[u16; 4]>, DrawError> {
    let mut texels = vec![[0; 4]; image.pixels().len()];
    image.write_f16_texels(&mut texels)?;
    Ok(texels)
}

fn values_across_the_half_range() -> Vec<f64> {
    let steps = [
        0.0,
        0.25,
        0.5,
        0.5 + f64::EPSILON,
        0.75,
        1.0 / 3.0,
        0.999_999,
    ];
    let largest_half = 65504.0;
    let magnitudes = (-27..=15)
        .flat_map(|exponent| steps.map(move |step| (1.0 + step) * 2.0_f64.powi(exponent)))
        .filter(|magnitude| *magnitude <= largest_half);
    let edges = [
        0.0,
        -0.0,
        largest_half,
        65519.99,
        2.0_f64.powi(-24),
        1.0 + 2.0_f64.powi(-11),
        1.0 + 2.0_f64.powi(-11) + 2.0_f64.powi(-40),
    ];
    magnitudes
        .chain(edges)
        .flat_map(|value| [value, -value])
        .collect()
}

#[test]
fn written_f16_texels_round_every_channel_as_one_pixel_rounds_its_own()
-> Result<(), ImageTestFailure> {
    let image = row_of(&values_across_the_half_range())?;
    let single = PixelExtent::new(1, 1)?;
    let one_by_one = (image.pixels().iter())
        .map(|pixel| f16_texels(&WorkingImage::from_pixels(single, vec![*pixel])?))
        .collect::<Result<Vec<_>, DrawError>>()?;
    assert_eq!(f16_texels(&image)?, one_by_one.concat());
    Ok(())
}

fn swept_values_below_the_half_overflow() -> impl Iterator<Item = f64> {
    let smallest_exponent_field = 983;
    let exponent_fields = 56;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let field = smallest_exponent_field + state % exponent_fields;
        let magnitude = f64::from_bits((field << 52) | (state >> 12));
        if state & 1 == 0 {
            magnitude
        } else {
            -magnitude
        }
    })
    .filter(|value| value.abs() < 65520.0)
    .take(60_000)
}

fn assert_nearest_half_with_ties_to_even(value: f64, bits: u16) {
    let sign_bit = 0x8000;
    assert_eq!(bits & sign_bit != 0, value.is_sign_negative(), "{value}");
    let magnitude_bits = bits & !sign_bit;
    let half = |bits: u16| f16::from_bits(bits).to_f64();
    let rounded = half(magnitude_bits);
    let distance = (value.abs() - rounded).abs();
    let below = magnitude_bits.checked_sub(1).map(half);
    let above = match magnitude_bits + 1 {
        0x7c00 => 65536.0,
        next => half(next),
    };
    for neighbour in below.into_iter().chain([above]) {
        let nearer = match distance.total_cmp(&(value.abs() - neighbour).abs()) {
            Ordering::Less => true,
            Ordering::Equal => magnitude_bits.is_multiple_of(2),
            Ordering::Greater => false,
        };
        assert!(
            nearer,
            "{value} rounded to {rounded}, but {neighbour} is at least as near"
        );
    }
}

#[test]
fn written_f16_texels_hold_the_nearest_half_with_ties_to_even() -> Result<(), ImageTestFailure> {
    let values: Vec<_> = (values_across_the_half_range().into_iter())
        .chain(swept_values_below_the_half_overflow())
        .collect();
    let texels = f16_texels(&row_of(&values)?)?;
    for (&value, &bits) in values.iter().zip(texels.as_flattened()) {
        assert_nearest_half_with_ties_to_even(value, bits);
    }
    Ok(())
}

#[test]
fn written_f16_texels_break_ties_by_every_bit_below_the_half_step() -> Result<(), ImageTestFailure>
{
    let step = |exponent: i32| 2.0_f64.powi(exponent);
    let cases = [
        (1.0 + step(-11) + step(-40), 0x3c01),
        (1.0 + step(-11), 0x3c00),
        (1.0 + 3.0 * step(-11), 0x3c02),
        (1.0 + 3.0 * step(-11) - step(-45), 0x3c01),
        (step(-25), 0x0000),
        (step(-25) + step(-60), 0x0001),
        (3.0 * step(-25), 0x0002),
        (-(step(-14) - step(-26)), 0x8400),
        (65519.99, 0x7bff),
    ];
    let values = cases.map(|(value, _)| value);
    let texels = f16_texels(&row_of(&values)?)?;
    for (&(value, expected), &bits) in cases.iter().zip(texels.as_flattened()) {
        assert_eq!(bits, expected, "{value}");
    }
    Ok(())
}

#[test]
fn written_f16_texels_refuse_a_channel_that_is_not_finite() -> Result<(), ImageTestFailure> {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let refused = f16_texels(&row_of(&[0.5, 0.25, value, 1.0])?);
        assert!(
            matches!(refused, Err(DrawError::Scalar(ScalarError::NotFinite(found))) if found.to_bits() == value.to_bits()),
            "{value} gave {refused:?}"
        );
    }
    Ok(())
}

#[test]
fn written_f16_texels_refuse_a_channel_beyond_the_largest_half() -> Result<(), ImageTestFailure> {
    let refused = f16_texels(&row_of(&[0.5, 65520.0, 0.25, 1.0])?);
    assert!(
        matches!(refused, Err(DrawError::Scalar(ScalarError::HalfFloatOverflow { value })) if value.to_bits() == 65520.0_f64.to_bits()),
        "{refused:?}"
    );
    Ok(())
}

#[test]
fn written_f16_texels_refuse_a_slot_of_another_pixel_count() -> Result<(), ImageTestFailure> {
    let image = row_of(&[0.5, 0.25, 0.125, 1.0, 0.0, 0.0, 0.0, 1.0])?;
    for slot_pixels in [1, 3] {
        let mut texels = vec![[0; 4]; slot_pixels];
        let refused = image.write_f16_texels(&mut texels);
        assert!(
            matches!(refused, Err(DrawError::PixelBufferLength { expected: 2, actual }) if actual == slot_pixels),
            "{slot_pixels} pixels gave {refused:?}"
        );
    }
    Ok(())
}
