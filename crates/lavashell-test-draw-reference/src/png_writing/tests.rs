// SPDX-License-Identifier: GPL-3.0-only
use super::{
    CodedPrimaries, CodedTransfer, IDENTITY_MATRIX, PngEncoding, PngSampleDepth, PngWriteError,
    encode_png,
};
use crate::host_output_encoder::{HostOutputEncoder, nearest_output_code};
use lavashell_draw::{
    DrawError, OutputColorSpace, PixelExtent, ScalarError, TransferFunction, WorkingColor,
    WorkingImage, WorkingPixel,
};
use moxcms::{CicpColorPrimaries, CmsError, MatrixCoefficients, TransferCharacteristics};
use png::{BitDepth, SrgbRenderingIntent};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    WritePng(#[from] PngWriteError),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error(transparent)]
    Read(#[from] png::DecodingError),
    #[error("the PNG decoder gives no {0}")]
    Missing(&'static str),
    #[error("the encoded value {0} has no sample code")]
    Uncoded(f64),
    #[error(transparent)]
    Index(#[from] std::num::TryFromIntError),
    #[error(transparent)]
    Pixels(#[from] crate::pixel_buffer::PixelBufferError),
}

#[test]
fn the_code_points_written_into_a_cicp_chunk_name_what_the_color_library_reads_from_them()
-> Result<(), CmsError> {
    let primaries = |coded: CodedPrimaries| CicpColorPrimaries::try_from(coded.code());
    let transfer = |coded: CodedTransfer| TransferCharacteristics::try_from(coded.code());
    assert_eq!(
        primaries(CodedPrimaries::DisplayP3)?,
        CicpColorPrimaries::Smpte432
    );
    assert_eq!(
        primaries(CodedPrimaries::Bt2020)?,
        CicpColorPrimaries::Bt2020
    );
    assert_eq!(
        transfer(CodedTransfer::Srgb)?,
        TransferCharacteristics::Srgb
    );
    assert_eq!(
        transfer(CodedTransfer::PerceptualQuantizer)?,
        TransferCharacteristics::Smpte2084
    );
    assert_eq!(
        MatrixCoefficients::try_from(IDENTITY_MATRIX)?,
        MatrixCoefficients::Identity
    );
    Ok(())
}

struct WrittenPng {
    depth: BitDepth,
    samples: Vec<u8>,
    srgb_intent: Option<SrgbRenderingIntent>,
    code_points: Option<[u8; 4]>,
}

fn written_png(file: &[u8]) -> Result<WrittenPng, TestError> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file)).read_info()?;
    let length = (reader.output_buffer_size()).ok_or(TestError::Missing("sample count"))?;
    let mut samples = vec![0; length];
    let frame = reader.next_frame(&mut samples)?;
    samples.truncate(frame.buffer_size());
    let info = reader.info();
    Ok(WrittenPng {
        depth: info.bit_depth,
        samples,
        srgb_intent: info.srgb,
        code_points: info.coding_independent_code_points.map(|points| {
            [
                points.color_primaries,
                points.transfer_function,
                points.matrix_coefficients,
                u8::from(points.is_video_full_range_image),
            ]
        }),
    })
}

#[test]
fn a_png_of_each_output_encoding_has_the_depth_of_its_samples_and_names_its_colour_space()
-> Result<(), TestError> {
    let image = WorkingImage::from_pixels(
        PixelExtent::new(1, 1)?,
        vec![WorkingColor::from_srgb_u8(200, 40, 30, 128).to_premultiplied()],
    )?;
    let srgb_chunk = (Some(SrgbRenderingIntent::Perceptual), None);
    let code_points = |primaries: u8, transfer: u8| (None, Some([primaries, transfer, 0, 1]));
    for (space, depth, color_chunks) in [
        (OutputColorSpace::SrgbRgba8, BitDepth::Eight, srgb_chunk),
        (
            OutputColorSpace::DisplayP3Rgba8,
            BitDepth::Eight,
            code_points(12, 13),
        ),
        (
            OutputColorSpace::Rec2020PqRgb10A2,
            BitDepth::Sixteen,
            code_points(9, 16),
        ),
        (
            OutputColorSpace::ScRgbRgba16F,
            BitDepth::Sixteen,
            code_points(9, 16),
        ),
        (
            OutputColorSpace::WorkingRgba16F,
            BitDepth::Sixteen,
            code_points(9, 16),
        ),
    ] {
        let written = written_png(&encode_png(&image, space)?)?;
        assert_eq!(written.depth, depth, "{space:?}");
        assert_eq!(
            (written.srgb_intent, written.code_points),
            color_chunks,
            "{space:?}"
        );
    }
    Ok(())
}

// https://www.itu.int/rec/R-REC-BT.2100
fn pq_of_nits(nits: f64) -> f64 {
    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
    let (c1, c2, c3) = (
        3424.0 / 4096.0,
        2413.0 / 4096.0 * 32.0,
        2392.0 / 4096.0 * 32.0,
    );
    let powered = (nits / 10_000.0).powf(m1);
    ((c1 + c2 * powered) / (1.0 + c3 * powered)).powf(m2)
}

#[test]
fn an_hdr_png_holds_the_pq_code_of_each_sample_without_dither() -> Result<(), TestError> {
    let reference_white_nits = 203.0;
    let white = WorkingPixel::new([1.0; 4])?;
    let image = WorkingImage::from_pixels(PixelExtent::new(4, 4)?, vec![white; 16])?;
    let target = pq_of_nits(reference_white_nits) * f64::from(u16::MAX);
    let distance = |code: u16| (f64::from(code) - target).abs();
    let nearest = (0..=u16::MAX).min_by(|&a, &b| distance(a).total_cmp(&distance(b)));
    let [high, low] = nearest
        .ok_or(TestError::Missing("a 16-bit code"))?
        .to_be_bytes();
    let pixel = [high, low, high, low, high, low, u8::MAX, u8::MAX];
    for space in [
        OutputColorSpace::Rec2020PqRgb10A2,
        OutputColorSpace::ScRgbRgba16F,
        OutputColorSpace::WorkingRgba16F,
    ] {
        let written = written_png(&encode_png(&image, space)?)?;
        assert_eq!(written.samples, pixel.repeat(16), "{space:?}");
    }
    Ok(())
}

const CODE_OFFSETS: [f64; 7] = [-0.5, -0.25, -1e-4, 0.0, 1e-4, 0.25, 0.499_999];
const OUT_OF_RANGE_CHANNELS: [f64; 6] = [-0.5, -0.0, 2.0, 5e-324, 1e300, -1e300];
const ALPHAS: [f64; 8] = [1.0, 0.0, 0.5, 1e-8, 0.999, 1.5, -0.25, 0.003_9];

fn linear_near_code(code: u32, offset: f64) -> f64 {
    let encoded = ((f64::from(code) + offset) / 255.0).clamp(0.0, 1.0);
    TransferFunction::Srgb.decode(encoded)
}

fn straight_channel(column: u32, row: u32, stride: u32) -> Result<f64, TestError> {
    let code = (column * stride + row) % 256;
    let choices = CODE_OFFSETS.len() + OUT_OF_RANGE_CHANNELS.len();
    let pick = usize::try_from(column * 3 + row * stride)? % choices;
    Ok(match CODE_OFFSETS.get(pick) {
        Some(&offset) => linear_near_code(code, offset),
        None => OUT_OF_RANGE_CHANNELS[pick - CODE_OFFSETS.len()],
    })
}

fn pixels_around_every_code() -> Result<WorkingImage, TestError> {
    let extent = PixelExtent::new(256, 24)?;
    let mut pixels = Vec::new();
    for (row, &alpha) in (0..extent.height()).zip(ALPHAS.iter().cycle()) {
        for column in 0..extent.width() {
            let coverage = alpha.clamp(0.0, 1.0);
            let [red, green, blue] = [
                straight_channel(column, row, 1)?,
                straight_channel(column, row, 7)?,
                straight_channel(column, row, 13)?,
            ];
            let pixel =
                WorkingPixel::new([red * coverage, green * coverage, blue * coverage, alpha])?;
            let repeats = usize::try_from(column % 3)? + 1;
            pixels.extend(std::iter::repeat_n(pixel, repeats));
        }
    }
    pixels.truncate(extent.pixel_count());
    Ok(WorkingImage::from_pixels(extent, pixels)?)
}

fn samples_of_each_pixel_encoded_alone(
    image: &WorkingImage,
    space: OutputColorSpace,
) -> Result<Vec<u8>, TestError> {
    let png = PngEncoding::of(space);
    let pixel_encoder = HostOutputEncoder::new(png.encoded_as);
    let mut samples = Vec::new();
    for y in 0..image.extent().height() {
        for (x, &pixel) in (0..).zip(image.row(y)) {
            let (encoded, steps) = match png.depth {
                PngSampleDepth::Eight => (
                    pixel_encoder.encode_straight_pixel_dithered(pixel, x, y),
                    u16::from(u8::MAX),
                ),
                PngSampleDepth::Sixteen => (pixel_encoder.encode_straight_pixel(pixel), u16::MAX),
            };
            for value in encoded {
                let code = nearest_output_code(value, steps).ok_or(TestError::Uncoded(value))?;
                match png.depth {
                    PngSampleDepth::Eight => {
                        samples.push(u8::try_from(code)?);
                    }
                    PngSampleDepth::Sixteen => samples.extend_from_slice(&code.to_be_bytes()),
                }
            }
        }
    }
    Ok(samples)
}

#[test]
fn every_png_sample_is_the_code_of_its_pixel_encoded_alone() -> Result<(), TestError> {
    let image = pixels_around_every_code()?;
    for space in OutputColorSpace::ALL {
        let written = written_png(&encode_png(&image, space)?)?;
        assert!(
            written.samples == samples_of_each_pixel_encoded_alone(&image, space)?,
            "{space:?}"
        );
    }
    Ok(())
}

#[test]
fn a_pixel_without_a_finite_encoding_fails_the_png_with_a_nan() -> Result<(), TestError> {
    let extent = PixelExtent::new(2, 1)?;
    let gray = WorkingPixel::new([0.5, 0.5, 0.5, 1.0])?;
    let mut image = WorkingImage::from_pixels(extent, vec![gray; 2])?;
    *image.pixel_mut(1, 0) = gray * f64::INFINITY * 0.0;
    for space in OutputColorSpace::ALL {
        let written = encode_png(&image, space);
        assert!(
            matches!(written, Err(PngWriteError::OutputCode { value }) if value.is_nan()),
            "{space:?} gave {written:?}"
        );
    }
    Ok(())
}

mod host_targets;
