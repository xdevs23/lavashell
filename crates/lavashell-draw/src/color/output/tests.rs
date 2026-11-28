// SPDX-License-Identifier: GPL-3.0-only
use super::{
    OutputColorSpace, OutputEncoding, SCRGB_WORKING_SCALE, linear_to_pq, ordered_dither_offset,
};
use crate::DrawError;
use crate::color::{ColorPrimaries, WorkingPixel, srgb_to_linear};
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;

fn encoded_square(
    space: OutputColorSpace,
    pixel: WorkingPixel,
) -> Result<super::PixelBuffer, DrawError> {
    let extent = PixelExtent::new(4, 4)?;
    let encoding = OutputEncoding::new(space);
    let mut image = WorkingImage::transparent(extent);
    let square = PixelRange {
        columns: 0..4,
        rows: 0..4,
    };
    image.fill(&square, pixel);
    let mut output = encoding.blank_buffer(extent);
    encoding.encode_region(&image, &square, &mut output)?;
    Ok(output)
}

#[test]
fn cie_chromaticity_matrices_preserve_d65_white_and_round_trip() {
    let srgb_to_2020 = ColorPrimaries::Srgb.to_primaries(ColorPrimaries::Rec2020);
    let rec2020_to_srgb = ColorPrimaries::Rec2020.to_primaries(ColorPrimaries::Srgb);
    for primaries in [ColorPrimaries::Srgb, ColorPrimaries::DisplayP3] {
        let white = primaries
            .to_primaries(ColorPrimaries::Rec2020)
            .mul_vec([1.0; 3]);
        assert!(
            white.iter().all(|channel| (channel - 1.0).abs() < 1e-12),
            "{white:?}"
        );
    }
    let sample = [0.73, 0.21, 0.48];
    let back = rec2020_to_srgb.mul_vec(srgb_to_2020.mul_vec(sample));
    assert!(sample.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-12));
}

#[test]
fn dither_offsets_of_the_4_by_4_matrix_have_zero_mean() {
    let total: f64 = (0..4)
        .flat_map(|y| (0..4).map(move |x| ordered_dither_offset(x, y)))
        .sum();
    assert_eq!(total, 0.0);
}

#[test]
fn dither_keeps_every_exact_8_bit_code_at_every_matrix_position() -> Result<(), DrawError> {
    for code in 0..=255_u8 {
        let linear = srgb_to_linear(f64::from(code) / 255.0);
        let gray = WorkingPixel::new([linear, linear, linear, 1.0])?;
        let output = encoded_square(OutputColorSpace::SrgbRgba8, gray)?;
        for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
            assert_eq!(
                output.pixel_rgba8(x, y)?,
                [code, code, code, 255],
                "at ({x}, {y})"
            );
        }
    }
    Ok(())
}

#[test]
fn half_float_output_has_no_dither() -> Result<(), DrawError> {
    let pixel = WorkingPixel::new([0.123_456, 0.654_321, 0.5, 1.0])?;
    let output = encoded_square(OutputColorSpace::ScRgbRgba16F, pixel)?;
    let first = output.pixel_rgba16f(0, 0)?;
    for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
        assert_eq!(output.pixel_rgba16f(x, y)?, first, "at ({x}, {y})");
    }
    Ok(())
}

#[test]
fn reference_white_of_203_nits_has_the_10_bit_pq_code_594() -> Result<(), DrawError> {
    let white = WorkingPixel::new([1.0; 4])?;
    let output = encoded_square(OutputColorSpace::Rec2020PqRgb10A2, white)?;
    assert_eq!(output.pixel_rgb10a2(0, 0)?.codes(), [594, 594, 594, 3]);
    assert!((linear_to_pq(1.0) - 0.580_688).abs() < 1e-3);
    Ok(())
}

#[test]
fn scrgb_output_scales_working_white_to_203_over_80() -> Result<(), DrawError> {
    let encoded = OutputEncoding::new(OutputColorSpace::ScRgbRgba16F).encode_pixel(
        WorkingPixel::new([1.0; 4])?,
        0,
        0,
    );
    assert!(
        encoded[..3]
            .iter()
            .all(|channel| (channel - SCRGB_WORKING_SCALE).abs() < 1e-9),
        "{encoded:?}"
    );
    Ok(())
}
