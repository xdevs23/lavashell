// SPDX-License-Identifier: GPL-3.0-only
use crate::encoded::{ImageHeader, ImageSize};
use crate::error::{ImageFileError, UnsupportedPngSamples};
use crate::orientation::Orientation;
use crate::samples::{DecodedSamples, SampleColor, SampleDepth, SampleLayout};
use lavashell_draw::{ColorPrimaries, TransferFunction};
use moxcms::{
    Chromaticity, CicpColorPrimaries, CicpProfile, ColorProfile, MatrixCoefficients, ToneReprCurve,
    TransferCharacteristics, XyY,
};
use png::{BitDepth, ColorType, Reader, Transformations};
use std::io::Cursor;

fn expanding_reader(bytes: &[u8]) -> Result<Reader<Cursor<&[u8]>>, ImageFileError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND);
    decoder
        .read_info()
        .map_err(|source| ImageFileError::ReadPng { source })
}

fn size_of(info: &png::Info<'_>) -> ImageSize {
    ImageSize {
        width: info.width,
        height: info.height,
    }
}

pub(crate) fn read_header(bytes: &[u8]) -> Result<ImageHeader, ImageFileError> {
    let reader = expanding_reader(bytes)?;
    let info = reader.info();
    Ok(ImageHeader {
        stored: size_of(info),
        orientation: Orientation::in_exif(info.exif_metadata.as_deref()),
    })
}

fn layout_of(
    color: ColorType,
    depth: BitDepth,
) -> Result<(SampleLayout, SampleDepth), ImageFileError> {
    let layout = match color {
        ColorType::Grayscale => SampleLayout::Gray,
        ColorType::GrayscaleAlpha => SampleLayout::GrayAlpha,
        ColorType::Rgb => SampleLayout::Rgb,
        ColorType::Rgba => SampleLayout::Rgba,
        ColorType::Indexed => {
            return Err(ImageFileError::UnsupportedPngLayout(
                UnsupportedPngSamples::Indexed,
            ));
        }
    };
    let depth = match depth {
        BitDepth::Eight => SampleDepth::Eight,
        BitDepth::Sixteen => SampleDepth::SixteenBigEndian,
        BitDepth::One => return Err(fewer_bits_than_a_byte(1)),
        BitDepth::Two => return Err(fewer_bits_than_a_byte(2)),
        BitDepth::Four => return Err(fewer_bits_than_a_byte(4)),
    };
    Ok((layout, depth))
}

const fn fewer_bits_than_a_byte(bits: u8) -> ImageFileError {
    ImageFileError::UnsupportedPngLayout(UnsupportedPngSamples::BitsPerSample(bits))
}

pub(crate) fn decode_samples(bytes: &[u8]) -> Result<DecodedSamples, ImageFileError> {
    let mut reader = expanding_reader(bytes)?;
    let (color, depth) = reader.output_color_type();
    let (layout, depth) = layout_of(color, depth)?;
    let size = size_of(reader.info());
    let length =
        (reader.output_buffer_size()).ok_or(ImageFileError::SampleCountOverflow { size })?;
    let mut samples = vec![0; length];
    let frame = reader
        .next_frame(&mut samples)
        .map_err(|source| ImageFileError::ReadPng { source })?;
    samples.truncate(frame.buffer_size());
    let color = sample_color(reader.info())?;
    Ok(DecodedSamples {
        size,
        layout,
        depth,
        bytes: samples,
        color,
    })
}

fn sample_color(info: &png::Info<'_>) -> Result<SampleColor, ImageFileError> {
    if let Some(profile) = &info.icc_profile {
        return SampleColor::embedded(profile);
    }
    Ok((info.coding_independent_code_points)
        .map(color_named_by)
        .transpose()?
        .or_else(|| color_of_gamma_and_chromaticities(info))
        .unwrap_or(SampleColor::SRGB))
}

fn color_named_by(points: png::CodingIndependentCodePoints) -> Result<SampleColor, ImageFileError> {
    if !points.is_video_full_range_image {
        return Err(ImageFileError::NarrowRangeCodePoints);
    }
    let unsupported = |source| ImageFileError::UnsupportedCodePoints {
        primaries: points.color_primaries,
        transfer: points.transfer_function,
        source,
    };
    let primaries = CicpColorPrimaries::try_from(points.color_primaries).map_err(unsupported)?;
    let transfer =
        TransferCharacteristics::try_from(points.transfer_function).map_err(unsupported)?;
    match encoded_color_named_by(primaries, transfer) {
        Some(color) => Ok(color),
        None => profile_named_by(primaries, transfer).map_err(unsupported),
    }
}

fn encoded_color_named_by(
    primaries: CicpColorPrimaries,
    transfer: TransferCharacteristics,
) -> Option<SampleColor> {
    let primaries = match primaries {
        CicpColorPrimaries::Bt709 => ColorPrimaries::Srgb,
        CicpColorPrimaries::Smpte432 => ColorPrimaries::DisplayP3,
        CicpColorPrimaries::Bt2020 => ColorPrimaries::Rec2020,
        _ => return None,
    };
    let transfer = match transfer {
        TransferCharacteristics::Srgb => TransferFunction::Srgb,
        TransferCharacteristics::Smpte2084 => TransferFunction::Pq,
        TransferCharacteristics::Linear => TransferFunction::Linear,
        _ => return None,
    };
    Some(SampleColor::Encoded {
        primaries,
        transfer,
    })
}

fn profile_named_by(
    primaries: CicpColorPrimaries,
    transfer: TransferCharacteristics,
) -> Result<SampleColor, moxcms::CmsError> {
    let _primaries_the_profile_takes = moxcms::ColorPrimaries::try_from(primaries)?;
    let _curve_the_profile_takes = ToneReprCurve::try_from(transfer)?;
    Ok(SampleColor::Profile(Box::new(ColorProfile::new_from_cicp(
        CicpProfile {
            color_primaries: primaries,
            transfer_characteristics: transfer,
            matrix_coefficients: MatrixCoefficients::Identity,
            full_range: true,
        },
    ))))
}

fn color_of_gamma_and_chromaticities(info: &png::Info<'_>) -> Option<SampleColor> {
    let (gamma, chromaticities) = (info.source_gamma?, info.source_chromaticities?);
    let xy = |(x, y): (png::ScaledFloat, png::ScaledFloat)| {
        Chromaticity::new(x.into_value(), y.into_value())
    };
    let white = xy(chromaticities.white);
    let mut profile = ColorProfile::new_srgb();
    profile.update_rgb_colorimetry(
        XyY {
            x: f64::from(white.x),
            y: f64::from(white.y),
            yb: 1.0,
        },
        moxcms::ColorPrimaries {
            red: xy(chromaticities.red),
            green: xy(chromaticities.green),
            blue: xy(chromaticities.blue),
        },
    );
    let curve = ToneReprCurve::Parametric(vec![1.0 / gamma.into_value()]);
    profile.red_trc = Some(curve.clone());
    profile.green_trc = Some(curve.clone());
    profile.blue_trc = Some(curve);
    Some(SampleColor::Profile(Box::new(profile)))
}
