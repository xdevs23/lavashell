// SPDX-License-Identifier: GPL-3.0-only
use crate::encoded::{ImageHeader, ImageSize};
use crate::error::ImageFileError;
use crate::orientation::Orientation;
use crate::samples::{DecodedSamples, SampleColor, SampleDepth, SampleLayout};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

struct ReadJpeg<'bytes> {
    decoder: JpegDecoder<ZCursor<&'bytes [u8]>>,
    size: ImageSize,
}

fn read_rgb(bytes: &[u8]) -> Result<ReadJpeg<'_>, ImageFileError> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder
        .decode_headers()
        .map_err(|source| ImageFileError::ReadJpeg { source })?;
    let info = decoder.info().ok_or(ImageFileError::MissingJpegHeader)?;
    let size = ImageSize {
        width: u32::from(info.width),
        height: u32::from(info.height),
    };
    Ok(ReadJpeg { decoder, size })
}

pub(crate) fn read_header(bytes: &[u8]) -> Result<ImageHeader, ImageFileError> {
    let read = read_rgb(bytes)?;
    Ok(ImageHeader {
        stored: read.size,
        orientation: Orientation::in_exif(read.decoder.exif().map(Vec::as_slice)),
    })
}

pub(crate) fn decode_samples(bytes: &[u8]) -> Result<DecodedSamples, ImageFileError> {
    let ReadJpeg { mut decoder, size } = read_rgb(bytes)?;
    let length =
        (decoder.output_buffer_size()).ok_or(ImageFileError::SampleCountOverflow { size })?;
    let mut samples = vec![0; length];
    decoder
        .decode_into(&mut samples)
        .map_err(|source| ImageFileError::ReadJpeg { source })?;
    let color =
        (decoder.icc_profile().as_deref()).map_or(Ok(SampleColor::SRGB), SampleColor::embedded)?;
    Ok(DecodedSamples {
        size,
        layout: SampleLayout::Rgb,
        depth: SampleDepth::Eight,
        bytes: samples,
        color,
    })
}
