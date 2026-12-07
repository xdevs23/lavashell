// SPDX-License-Identifier: GPL-3.0-only
use super::{
    HostOutputEncoder, encode_transfer, linear_to_pq, linear_to_srgb, nearest_output_code,
};
use crate::pixel_buffer::{PixelBuffer, PixelBufferError, Rgb10A2Pixel};
use lavashell_draw::{
    DrawError, OutputColorSpace, PixelExtent, PixelRange, SCRGB_WORKING_SCALE, ScalarError,
    TransferFunction, WorkingImage, WorkingPixel,
};

#[derive(Debug, thiserror::Error)]
enum EncodingTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error(transparent)]
    Pixels(#[from] PixelBufferError),
    #[error("the encoded value {0} has no 8-bit code")]
    Uncoded(f64),
}

fn encoded_square(
    space: OutputColorSpace,
    pixel: WorkingPixel,
) -> Result<PixelBuffer, EncodingTestFailure> {
    let extent = PixelExtent::new(4, 4)?;
    let encoder = HostOutputEncoder::new(space);
    let mut image = WorkingImage::transparent(extent);
    let square = PixelRange {
        columns: 0..4,
        rows: 0..4,
    };
    image.fill(&square, pixel);
    let mut output = encoder.blank_buffer(extent);
    encoder.encode_region(&image, &square, &mut output)?;
    Ok(output)
}

fn srgb_to_linear(encoded: f64) -> f64 {
    TransferFunction::Srgb.decode(encoded)
}

#[test]
fn dither_keeps_every_exact_8_bit_code_at_every_matrix_position() -> Result<(), EncodingTestFailure>
{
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
fn half_float_output_has_no_dither() -> Result<(), EncodingTestFailure> {
    let pixel = WorkingPixel::new([0.123_456, 0.654_321, 0.5, 1.0])?;
    let output = encoded_square(OutputColorSpace::ScRgbRgba16F, pixel)?;
    let first = output.pixel_rgba16f(0, 0)?;
    for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
        assert_eq!(output.pixel_rgba16f(x, y)?, first, "at ({x}, {y})");
    }
    Ok(())
}

#[test]
fn reference_white_of_203_nits_has_the_10_bit_pq_code_594() -> Result<(), EncodingTestFailure> {
    let white = WorkingPixel::new([1.0; 4])?;
    let output = encoded_square(OutputColorSpace::Rec2020PqRgb10A2, white)?;
    assert_eq!(output.pixel_rgb10a2(0, 0)?.codes(), [594, 594, 594, 3]);
    assert!((linear_to_pq(1.0) - 0.580_688).abs() < 1e-3);
    Ok(())
}

#[test]
fn every_transfer_decodes_what_it_encodes() {
    for (transfer, largest) in [
        (TransferFunction::Srgb, 1.0),
        (TransferFunction::Pq, 10_000.0 / 203.0),
        (TransferFunction::ScRgb, 4.0),
        (TransferFunction::Linear, 4.0),
    ] {
        for step in 0..=64 {
            let linear = largest * f64::from(step) / 64.0;
            let decoded = transfer.decode(encode_transfer(transfer, linear));
            assert!(
                (decoded - linear).abs() < 1e-9 * largest,
                "{transfer:?} {linear} {decoded}"
            );
        }
    }
}

#[test]
fn scrgb_output_scales_working_white_to_203_over_80() -> Result<(), EncodingTestFailure> {
    let encoded = HostOutputEncoder::new(OutputColorSpace::ScRgbRgba16F).encode_pixel(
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

#[test]
fn a_packed_10_bit_pixel_reads_red_from_the_lowest_bits_and_alpha_from_the_highest() {
    let packed = 0b10_0000000011_1000000001_0111111110;
    assert_eq!(
        Rgb10A2Pixel::from_packed(packed).codes(),
        [0b01_1111_1110, 0b10_0000_0001, 0b00_0000_0011, 0b10]
    );
}

#[test]
fn an_image_that_applies_the_srgb_curve_on_write_holds_the_curve_of_each_premultiplied_channel()
-> Result<(), EncodingTestFailure> {
    let (linear, alpha) = (0.5, 0.5);
    let gray = WorkingPixel::new([linear * alpha, linear * alpha, linear * alpha, alpha])?;
    let code = |encoded: f64| {
        nearest_output_code(encoded, 255)
            .and_then(|code| u8::try_from(code).ok())
            .ok_or(EncodingTestFailure::Uncoded(encoded))
    };
    let written = code(linear_to_srgb(linear * alpha))?;
    let alpha_code = code(alpha)?;
    let output = encoded_square(OutputColorSpace::SrgbRgba8EncodedOnWrite, gray)?;
    for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
        assert_eq!(
            output.pixel_rgba8(x, y)?,
            [written, written, written, alpha_code],
            "at ({x}, {y})"
        );
    }
    Ok(())
}

#[test]
fn an_opaque_pixel_is_written_as_its_straight_codes_unless_the_curve_is_applied_on_write()
-> Result<(), EncodingTestFailure> {
    let opaque = WorkingPixel::new([0.2, 0.4, 0.6, 1.0])?;
    let brighter_than_opaque = WorkingPixel::new([0.2, 0.4, 0.6, 1.5])?;
    let translucent = WorkingPixel::new([0.2, 0.4, 0.6, 0.999])?;
    for (space, writes_opaque_straight) in [
        (OutputColorSpace::SrgbRgba8, true),
        (OutputColorSpace::DisplayP3Rgba8, true),
        (OutputColorSpace::SrgbRgba8EncodedOnWrite, false),
    ] {
        let encoder = HostOutputEncoder::new(space);
        for pixel in [opaque, brighter_than_opaque] {
            assert_eq!(
                encoder.writes_straight_codes(pixel),
                writes_opaque_straight,
                "{space:?}"
            );
        }
        assert!(!encoder.writes_straight_codes(translucent), "{space:?}");
    }
    Ok(())
}

#[test]
fn a_pixel_written_as_straight_codes_encodes_to_its_straight_dithered_values()
-> Result<(), EncodingTestFailure> {
    let levels = [-0.25, 0.0, 0.001, 0.2, 0.5, 0.75, 1.0, 1.25];
    for space in [
        OutputColorSpace::SrgbRgba8,
        OutputColorSpace::DisplayP3Rgba8,
    ] {
        let encoder = HostOutputEncoder::new(space);
        for (&level, &alpha) in levels.iter().zip([1.0, 1.5].iter().cycle()) {
            let pixel = WorkingPixel::new([level, 1.0 - level, level * 0.5, alpha])?;
            assert!(encoder.writes_straight_codes(pixel), "{space:?} {pixel:?}");
            for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
                let written = encoder.encode_pixel(pixel, x, y).map(f64::to_bits);
                let straight =
                    (encoder.encode_straight_pixel_dithered(pixel, x, y)).map(f64::to_bits);
                assert_eq!(written, straight, "{space:?} {pixel:?} at ({x}, {y})");
            }
        }
    }
    Ok(())
}
