// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{
    ColorPrimaries, DrawError, LinearRec2020, OutputColorSpace, OutputEncoding, PixelExtent,
    ScalarError, TransferFunction, UnitInterval, WorkingColor, WorkingImage, WorkingPixel,
};
use png::{BitDepth, ColorType};

const SOLID_JPEG: &[u8] = include_bytes!("tests/solid.jpg");
const SOLID_COLOR: [u8; 3] = [48, 96, 144];
const SPLIT_JPEG: &[u8] = include_bytes!("tests/red-left-blue-right.jpg");
const TURNED_SPLIT_JPEG: &[u8] = include_bytes!("tests/red-left-blue-right-turned-by-exif.jpg");
const RED: [u8; 3] = [200, 40, 30];
const BLUE: [u8; 3] = [20, 90, 220];
const JPEG_QUANTIZATION_IN_CODES: f64 = 3.0;
const ORDERED_DITHER_IN_CODES: f64 = 0.5;
const ROUNDING_TO_A_CODE: f64 = 0.5;
const PROFILE_CURVES_AT_SIXTEEN_BITS: f64 = 1.0 / 4096.0;
const ANY_SIZE: LargestImage = LargestImage { side: 1 << 14 };

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Image(#[from] ImageFileError),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error(transparent)]
    Write(#[from] png::EncodingError),
    #[error(transparent)]
    Read(#[from] png::DecodingError),
    #[error(transparent)]
    Profile(#[from] moxcms::CmsError),
    #[error("the PNG decoder gives no {0}")]
    Missing(&'static str),
    #[error("{0:?} is not stored in codes")]
    Uncoded(OutputColorSpace),
}

struct PngFixture<'a> {
    width: u32,
    height: u32,
    color: ColorType,
    depth: BitDepth,
    samples: &'a [u8],
    palette: Option<Vec<u8>>,
    profile: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
}

fn png_of(fixture: PngFixture<'_>) -> Result<Vec<u8>, TestError> {
    let mut file = Vec::new();
    let mut info = png::Info::with_size(fixture.width, fixture.height);
    info.color_type = fixture.color;
    info.bit_depth = fixture.depth;
    info.palette = fixture.palette.map(Into::into);
    info.icc_profile = fixture.profile.map(Into::into);
    info.exif_metadata = fixture.exif.map(Into::into);
    let mut writer = png::Encoder::with_info(&mut file, info)?.write_header()?;
    writer.write_image_data(fixture.samples)?;
    writer.finish()?;
    Ok(file)
}

fn decoded(bytes: &[u8]) -> Result<WorkingImage, TestError> {
    let image = EncodedImage::read(bytes)?;
    Ok(image.decode(image.size(), ANY_SIZE)?)
}

fn srgb(rgb: [u8; 3], alpha: u8) -> WorkingPixel {
    let [red, green, blue] = rgb;
    WorkingColor::from_srgb_u8(red, green, blue, alpha).to_premultiplied()
}

fn srgb_codes_of(pixel: WorkingPixel) -> [f64; 3] {
    let [red, green, blue, _alpha] = (OutputEncoding::new(OutputColorSpace::SrgbRgba8))
        .encode_straight_pixel_dithered(pixel, 0, 0);
    [red, green, blue].map(|channel| channel * f64::from(u8::MAX))
}

fn assert_near_srgb(pixel: WorkingPixel, expected: [u8; 3]) {
    let codes = srgb_codes_of(pixel);
    let near = (codes.iter().zip(expected)).all(|(code, expected)| {
        (code - f64::from(expected)).abs() <= JPEG_QUANTIZATION_IN_CODES + ORDERED_DITHER_IN_CODES
    });
    assert!(near, "{codes:?} is not near {expected:?}");
}

#[test]
fn an_srgb_png_decodes_to_the_premultiplied_working_colour_of_its_samples() -> Result<(), TestError>
{
    let samples = [48, 96, 144, 255, 200, 40, 30, 128];
    let png = png_of(PngFixture {
        width: 2,
        height: 1,
        color: ColorType::Rgba,
        depth: BitDepth::Eight,
        samples: &samples,
        palette: None,
        profile: None,
        exif: None,
    })?;
    let image = decoded(&png)?;
    assert_eq!(image.pixels(), [srgb([48, 96, 144], 255), srgb(RED, 128)]);
    Ok(())
}

#[test]
fn a_sixteen_bit_png_keeps_the_samples_finer_than_a_byte() -> Result<(), TestError> {
    let codes: [u16; 3] = [0x1234, 0x8001, 0xfedc];
    let samples: Vec<u8> = codes.iter().flat_map(|code| code.to_be_bytes()).collect();
    let png = png_of(PngFixture {
        width: 1,
        height: 1,
        color: ColorType::Rgb,
        depth: BitDepth::Sixteen,
        samples: &samples,
        palette: None,
        profile: None,
        exif: None,
    })?;
    let [red, green, blue] = ColorPrimaries::Srgb
        .to_primaries(ColorPrimaries::Rec2020)
        .mul_vec(
            codes.map(|code| TransferFunction::Srgb.decode(f64::from(code) / f64::from(u16::MAX))),
        );
    let expected = WorkingColor::new(LinearRec2020::new(red, green, blue)?, UnitInterval::ONE);
    assert_eq!(decoded(&png)?.pixels(), [expected.to_premultiplied()]);
    Ok(())
}

#[test]
fn a_gray_png_with_alpha_decodes_its_gray_through_the_transfer_and_keeps_its_alpha()
-> Result<(), TestError> {
    let samples = [0, 0, 10, 255, 96, 128, 255, 1];
    let png = png_of(PngFixture {
        width: 4,
        height: 1,
        color: ColorType::GrayscaleAlpha,
        depth: BitDepth::Eight,
        samples: &samples,
        palette: None,
        profile: None,
        exif: None,
    })?;
    let expected: Vec<_> = (samples.as_chunks().0.iter())
        .map(|&[gray, alpha]| srgb([gray; 3], alpha))
        .collect();
    assert_eq!(decoded(&png)?.pixels(), expected);
    Ok(())
}

#[test]
fn a_sixteen_bit_png_with_alpha_keeps_its_alpha_out_of_the_transfer() -> Result<(), TestError> {
    let codes: [u16; 4] = [0x1234, 0x8001, 0xfedc, 0x4000];
    let samples: Vec<u8> = codes.iter().flat_map(|code| code.to_be_bytes()).collect();
    let png = png_of(PngFixture {
        width: 1,
        height: 1,
        color: ColorType::Rgba,
        depth: BitDepth::Sixteen,
        samples: &samples,
        palette: None,
        profile: None,
        exif: None,
    })?;
    let [red, green, blue, alpha] = codes.map(|code| f64::from(code) / f64::from(u16::MAX));
    let [red, green, blue] = ColorPrimaries::Srgb
        .to_primaries(ColorPrimaries::Rec2020)
        .mul_vec([red, green, blue].map(|sample| TransferFunction::Srgb.decode(sample)));
    let expected = WorkingColor::new(
        LinearRec2020::new(red, green, blue)?,
        UnitInterval::new(alpha)?,
    );
    assert_eq!(decoded(&png)?.pixels(), [expected.to_premultiplied()]);
    Ok(())
}

fn display_p3_png(samples: [u8; 3]) -> Result<Vec<u8>, TestError> {
    png_of(PngFixture {
        width: 1,
        height: 1,
        color: ColorType::Rgb,
        depth: BitDepth::Eight,
        samples: &samples,
        palette: None,
        profile: Some(moxcms::ColorProfile::new_display_p3().encode()?),
        exif: None,
    })
}

fn srgb_transfer_decoded(code: u8) -> f64 {
    let encoded = f64::from(code) / f64::from(u8::MAX);
    if encoded <= 0.040_45 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

fn display_p3_in_rec2020(samples: [u8; 3]) -> [f64; 3] {
    ColorPrimaries::DisplayP3
        .to_primaries(ColorPrimaries::Rec2020)
        .mul_vec(samples.map(srgb_transfer_decoded))
}

#[test]
fn a_png_with_an_embedded_profile_decodes_through_that_profile() -> Result<(), TestError> {
    let samples = [200, 150, 100];
    let [red, green, blue] = display_p3_in_rec2020(samples);
    let expected = WorkingColor::new(LinearRec2020::new(red, green, blue)?, UnitInterval::ONE);
    let decoded_pixel = decoded(&display_p3_png(samples)?)?.pixel(0, 0);
    let difference = (decoded_pixel.channels().into_iter())
        .zip(expected.to_premultiplied().channels())
        .map(|(decoded, expected)| (decoded - expected).abs())
        .fold(0.0, f64::max);
    assert!(difference < PROFILE_CURVES_AT_SIXTEEN_BITS, "{difference}");
    Ok(())
}

#[test]
fn a_profile_colour_outside_rec2020_keeps_its_place_outside_rec2020() -> Result<(), TestError> {
    let red = [255, 0, 0];
    let [_red, _green, beyond_blue] = display_p3_in_rec2020(red);
    assert!(beyond_blue < 0.0);
    let [_decoded_red, _decoded_green, decoded_blue] =
        decoded(&display_p3_png(red)?)?.pixel(0, 0).color_channels();
    assert!(
        (decoded_blue - beyond_blue).abs() < PROFILE_CURVES_AT_SIXTEEN_BITS,
        "{decoded_blue} against {beyond_blue}"
    );
    Ok(())
}

fn png_naming_code_points(code_points: [u8; 4], samples: [u8; 3]) -> Result<Vec<u8>, TestError> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 1, 1);
    encoder.set_color(ColorType::Rgb);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_chunk(png::chunk::cICP, &code_points)?;
    writer.write_image_data(&samples)?;
    writer.finish()?;
    Ok(file)
}

// https://www.itu.int/rec/R-REC-BT.709
fn bt709_transfer_decoded(code: u8) -> f64 {
    let encoded = f64::from(code) / f64::from(u8::MAX);
    if encoded < 4.5 * 0.018 {
        encoded / 4.5
    } else {
        ((encoded + 0.099) / 1.099).powf(1.0 / 0.45)
    }
}

#[test]
fn a_png_naming_the_bt709_transfer_decodes_through_that_transfer() -> Result<(), TestError> {
    let samples = [128, 64, 200];
    let bt709_primaries_and_transfer = [1, 1, 0, 1];
    let [red, green, blue] = ColorPrimaries::Srgb
        .to_primaries(ColorPrimaries::Rec2020)
        .mul_vec(samples.map(bt709_transfer_decoded));
    let decoded_pixel = decoded(&png_naming_code_points(
        bt709_primaries_and_transfer,
        samples,
    )?)?
    .pixel(0, 0);
    let difference = (decoded_pixel.color_channels().into_iter())
        .zip([red, green, blue])
        .map(|(decoded, expected)| (decoded - expected).abs())
        .fold(0.0, f64::max);
    assert!(difference < PROFILE_CURVES_AT_SIXTEEN_BITS, "{difference}");
    Ok(())
}

#[test]
fn a_png_naming_narrow_range_samples_is_refused() {
    let narrow_range = [1, 13, 0, 0];
    let refused = png_naming_code_points(narrow_range, [1, 2, 3]).and_then(|png| decoded(&png));
    assert!(matches!(
        refused,
        Err(TestError::Image(ImageFileError::NarrowRangeCodePoints))
    ));
}

#[test]
fn a_png_naming_unspecified_primaries_is_refused() {
    let unspecified_primaries = [2, 13, 0, 1];
    let refused =
        png_naming_code_points(unspecified_primaries, [1, 2, 3]).and_then(|png| decoded(&png));
    assert!(matches!(
        refused,
        Err(TestError::Image(ImageFileError::UnsupportedCodePoints {
            primaries: 2,
            transfer: 13,
            ..
        }))
    ));
}

#[test]
fn jpeg_and_png_pixels_survive_decoding_and_png_export() -> Result<(), TestError> {
    let image = decoded(SOLID_JPEG)?;
    assert_near_srgb(image.pixel(4, 4), SOLID_COLOR);
    let exported = encode_png(&image, OutputColorSpace::SrgbRgba8)?;
    assert_near_srgb(decoded(&exported)?.pixel(4, 4), SOLID_COLOR);
    Ok(())
}

#[test]
fn a_jpeg_without_exif_orientation_keeps_its_stored_layout() -> Result<(), TestError> {
    let image = decoded(SPLIT_JPEG)?;
    assert_eq!((image.extent().width(), image.extent().height()), (32, 16));
    assert_near_srgb(image.pixel(4, 8), RED);
    assert_near_srgb(image.pixel(28, 8), BLUE);
    Ok(())
}

#[test]
fn a_jpeg_turned_by_its_exif_orientation_decodes_upright() -> Result<(), TestError> {
    let image = decoded(TURNED_SPLIT_JPEG)?;
    assert_eq!((image.extent().width(), image.extent().height()), (16, 32));
    assert_near_srgb(image.pixel(8, 4), RED);
    assert_near_srgb(image.pixel(8, 28), BLUE);
    Ok(())
}

#[test]
fn an_encoded_image_takes_the_size_that_its_header_states() -> Result<(), TestError> {
    let png = png_of(PngFixture {
        width: 3,
        height: 5,
        color: ColorType::Grayscale,
        depth: BitDepth::Eight,
        samples: &[0; 15],
        palette: None,
        profile: None,
        exif: None,
    })?;
    for (bytes, width, height) in [
        (png.as_slice(), 3, 5),
        (SPLIT_JPEG, 32, 16),
        (TURNED_SPLIT_JPEG, 16, 32),
    ] {
        assert_eq!(
            EncodedImage::read(bytes)?.size(),
            ImageSize { width, height }
        );
    }
    Ok(())
}

#[test]
fn an_image_decodes_while_it_has_no_more_pixels_than_the_largest_square_image()
-> Result<(), TestError> {
    let largest = LargestImage { side: 4096 };
    let size = |width, height| ImageSize { width, height };
    assert!(largest.holds(size(4096, 4096)));
    assert!(largest.holds(size(16384, 1024)));
    assert!(!largest.holds(size(4097, 4096)));
    let widest = LargestImage { side: u32::MAX };
    assert!(widest.holds(size(u32::MAX, u32::MAX)));
    let image = EncodedImage::read(SPLIT_JPEG)?;
    let refused = image.decode(image.size(), LargestImage { side: 16 });
    assert!(matches!(
        refused,
        Err(ImageFileError::TooManyPixels { size, .. }) if size == image.size()
    ));
    Ok(())
}

#[test]
fn an_image_that_declares_another_size_than_its_pixels_is_left_out() -> Result<(), TestError> {
    let image = EncodedImage::read(SPLIT_JPEG)?;
    let declared = ImageSize {
        width: 16,
        height: 32,
    };
    let refused = image.decode(declared, ANY_SIZE);
    assert!(matches!(
        refused,
        Err(ImageFileError::DeclaredSize { declared: left, stated })
            if left == declared && stated == image.size()
    ));
    Ok(())
}

struct WrittenPng {
    depth: BitDepth,
    samples: Vec<u8>,
    srgb_intent: Option<u8>,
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
        srgb_intent: info.srgb.map(|intent| intent as u8),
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
    let image = WorkingImage::from_pixels(PixelExtent::new(1, 1)?, vec![srgb(RED, 128)])?;
    let srgb_chunk = (Some(0), None);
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

fn assert_export_decodes_back(
    image: &WorkingImage,
    space: OutputColorSpace,
    encoded_as: OutputColorSpace,
) -> Result<(), TestError> {
    let decoded_image = decoded(&encode_png(image, space)?)?;
    let encoding = OutputEncoding::new(encoded_as);
    let [steps, ..] = (encoded_as.format().code_steps()).ok_or(TestError::Uncoded(encoded_as))?;
    for (x, (&pixel, &decoded_pixel)) in
        (0..).zip(image.pixels().iter().zip(decoded_image.pixels()))
    {
        let original = encoding.encode_straight_pixel_dithered(pixel, x, 0);
        let decoded_back = encoding.encode_straight_pixel_dithered(decoded_pixel, x, 0);
        let near = (original.iter().zip(decoded_back)).all(|(original, decoded_back)| {
            (original - decoded_back).abs() * f64::from(steps)
                <= ORDERED_DITHER_IN_CODES + ROUNDING_TO_A_CODE
        });
        assert!(
            near,
            "{space:?}: {original:?} came back as {decoded_back:?}"
        );
    }
    Ok(())
}

#[test]
fn display_p3_and_pq_exports_decode_back_to_their_colours() -> Result<(), TestError> {
    let pixels = vec![srgb(SOLID_COLOR, 255), srgb(RED, 255), srgb(BLUE, 255)];
    let image = WorkingImage::from_pixels(PixelExtent::new(3, 1)?, pixels)?;
    for space in [
        OutputColorSpace::DisplayP3Rgba8,
        OutputColorSpace::Rec2020PqRgb10A2,
    ] {
        assert_export_decodes_back(&image, space, space)?;
    }
    Ok(())
}

#[test]
fn hdr_exports_keep_a_colour_brighter_than_reference_white() -> Result<(), TestError> {
    let brighter = WorkingPixel::new([2.5, 2.5, 2.5, 1.0])?;
    let image = WorkingImage::from_pixels(PixelExtent::new(1, 1)?, vec![brighter])?;
    for space in [
        OutputColorSpace::ScRgbRgba16F,
        OutputColorSpace::WorkingRgba16F,
    ] {
        assert_export_decodes_back(&image, space, OutputColorSpace::Rec2020PqRgb10A2)?;
    }
    Ok(())
}

#[test]
fn an_indexed_png_decodes_to_the_colours_of_its_palette() -> Result<(), TestError> {
    let [solid_red, solid_green, solid_blue] = SOLID_COLOR;
    let [red, green, blue] = RED;
    let png = png_of(PngFixture {
        width: 2,
        height: 1,
        color: ColorType::Indexed,
        depth: BitDepth::Eight,
        samples: &[1, 0],
        palette: Some(vec![solid_red, solid_green, solid_blue, red, green, blue]),
        profile: None,
        exif: None,
    })?;
    assert_eq!(
        decoded(&png)?.pixels(),
        [srgb(RED, 255), srgb(SOLID_COLOR, 255)]
    );
    Ok(())
}

#[test]
fn a_grayscale_png_with_a_gray_profile_decodes_through_its_curve() -> Result<(), TestError> {
    let gamma = 2.2;
    let sample = 128;
    let png = png_of(PngFixture {
        width: 1,
        height: 1,
        color: ColorType::Grayscale,
        depth: BitDepth::Eight,
        samples: &[sample],
        palette: None,
        profile: Some(moxcms::ColorProfile::new_gray_with_gamma(gamma).encode()?),
        exif: None,
    })?;
    let luminance = (f64::from(sample) / f64::from(u8::MAX)).powf(f64::from(gamma));
    let decoded_pixel = decoded(&png)?.pixel(0, 0);
    let difference = (decoded_pixel.color_channels().into_iter())
        .map(|channel| (channel - luminance).abs())
        .fold(0.0, f64::max);
    assert!(
        difference < PROFILE_CURVES_AT_SIXTEEN_BITS,
        "{decoded_pixel:?}"
    );
    Ok(())
}

// https://www.cipa.jp/std/documents/e/DC-008-Translation-2019-E.pdf
fn little_endian_exif_with_orientation(orientation: u16) -> Vec<u8> {
    let orientation_tag: u16 = 0x0112;
    let short_type: u16 = 3;
    let header = [b'I', b'I', 42, 0, 8, 0, 0, 0];
    let entry = [
        1_u16.to_le_bytes().as_slice(),
        &orientation_tag.to_le_bytes(),
        &short_type.to_le_bytes(),
        &1_u32.to_le_bytes(),
        &orientation.to_le_bytes(),
        &[0, 0],
    ]
    .concat();
    let no_next_directory = 0_u32.to_le_bytes();
    [header.as_slice(), &entry, &no_next_directory].concat()
}

#[test]
fn a_png_turned_by_little_endian_exif_orientation_decodes_upright() -> Result<(), TestError> {
    let [red, green, blue] = RED;
    let [other_red, other_green, other_blue] = BLUE;
    let turned_90_clockwise = 6;
    let png = png_of(PngFixture {
        width: 2,
        height: 1,
        color: ColorType::Rgb,
        depth: BitDepth::Eight,
        samples: &[red, green, blue, other_red, other_green, other_blue],
        palette: None,
        profile: None,
        exif: Some(little_endian_exif_with_orientation(turned_90_clockwise)),
    })?;
    let image = decoded(&png)?;
    assert_eq!((image.extent().width(), image.extent().height()), (1, 2));
    assert_eq!(image.pixels(), [srgb(RED, 255), srgb(BLUE, 255)]);
    Ok(())
}

#[test]
fn decoded_samples_that_do_not_fill_the_size_fail_as_a_sample_count_and_not_as_an_extent() {
    let one_pixel_short = samples::DecodedSamples {
        size: ImageSize {
            width: 2,
            height: 1,
        },
        layout: samples::SampleLayout::Rgb,
        depth: samples::SampleDepth::Eight,
        bytes: vec![0; 3],
        color: samples::SampleColor::SRGB,
    };
    assert!(matches!(
        one_pixel_short.into_working(),
        Err(ImageFileError::DecodedSampleCount { .. })
    ));
}
