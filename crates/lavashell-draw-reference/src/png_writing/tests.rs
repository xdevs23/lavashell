// SPDX-License-Identifier: GPL-3.0-only
use super::{CodedPrimaries, CodedTransfer, IDENTITY_MATRIX, PngWriteError, encode_png};
use lavashell_draw::{
    DrawError, OutputColorSpace, PixelExtent, ScalarError, WorkingColor, WorkingImage, WorkingPixel,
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
