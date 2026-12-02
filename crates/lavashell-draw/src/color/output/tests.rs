// SPDX-License-Identifier: GPL-3.0-only
use super::{
    OutputColorSpace, OutputEncoding, Rgb10A2Pixel, SCRGB_WORKING_SCALE, TransferFunction,
    linear_to_pq, ordered_dither_offset,
};
use crate::DrawError;
use crate::color::{ColorPrimaries, WorkingPixel, linear_to_srgb, srgb_to_linear};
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
fn every_transfer_decodes_what_it_encodes() {
    for (transfer, largest) in [
        (TransferFunction::Srgb, 1.0),
        (TransferFunction::Pq, 10_000.0 / 203.0),
        (TransferFunction::ScRgb, 4.0),
        (TransferFunction::Linear, 4.0),
    ] {
        for step in 0..=64 {
            let linear = largest * f64::from(step) / 64.0;
            let decoded = transfer.decode(transfer.encode(linear));
            assert!(
                (decoded - linear).abs() < 1e-9 * largest,
                "{transfer:?} {linear} {decoded}"
            );
        }
    }
}

#[test]
fn each_decoded_byte_is_its_transfer_decoding_of_the_byte_over_255() {
    for byte in 0..=u8::MAX {
        let encoded = f64::from(byte) / 255.0;
        assert_eq!(
            TransferFunction::Srgb.decoded_bytes()[usize::from(byte)].to_bits(),
            srgb_to_linear(encoded).to_bits(),
            "sRGB byte {byte}"
        );
        for transfer in TransferFunction::ALL {
            assert_eq!(
                transfer.decoded_bytes()[usize::from(byte)].to_bits(),
                transfer.decode(encoded).to_bits(),
                "{transfer:?} byte {byte}"
            );
        }
    }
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
-> Result<(), DrawError> {
    let (linear, alpha) = (0.5, 0.5);
    let gray = WorkingPixel::new([linear * alpha, linear * alpha, linear * alpha, alpha])?;
    let code = |encoded: f64| {
        super::nearest_output_code(encoded, 255).and_then(|code| u8::try_from(code).ok())
    };
    let written = code(linear_to_srgb(linear * alpha))
        .ok_or(DrawError::OutsideWorkingRange { value: linear })?;
    let alpha_code = code(alpha).ok_or(DrawError::OutsideWorkingRange { value: alpha })?;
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
