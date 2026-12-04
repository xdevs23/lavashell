// SPDX-License-Identifier: GPL-3.0-only
use crate::host_output_encoder::{HostOutputEncoder, nearest_output_code};
use lavashell_draw::{OutputColorSpace, WorkingImage};
use png::{BitDepth, ColorType, SrgbRenderingIntent};
use std::io::Write;

#[derive(Debug, thiserror::Error)]
pub enum PngWriteError {
    #[error("the encoded value {value} has no sample code of the PNG image")]
    OutputCode { value: f64 },
    #[error("cannot write the PNG image")]
    WritePng(#[source] png::EncodingError),
}

#[derive(Clone, Copy)]
enum PngSampleDepth {
    Eight,
    Sixteen,
}

impl PngSampleDepth {
    const fn bit_depth(self) -> BitDepth {
        match self {
            Self::Eight => BitDepth::Eight,
            Self::Sixteen => BitDepth::Sixteen,
        }
    }

    fn append(self, encoded: f64, samples: &mut Vec<u8>) -> Result<(), PngWriteError> {
        let unencodable = || PngWriteError::OutputCode { value: encoded };
        match self {
            Self::Eight => {
                let code =
                    nearest_output_code(encoded, u16::from(u8::MAX)).ok_or_else(unencodable)?;
                samples.push(u8::try_from(code).map_err(|_code_above_a_byte| unencodable())?);
            }
            Self::Sixteen => {
                let code = nearest_output_code(encoded, u16::MAX).ok_or_else(unencodable)?;
                samples.extend_from_slice(&code.to_be_bytes());
            }
        }
        Ok(())
    }
}

// https://www.itu.int/rec/T-REC-H.273
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CodedPrimaries {
    Bt2020,
    DisplayP3,
}

impl CodedPrimaries {
    const fn code(self) -> u8 {
        match self {
            Self::Bt2020 => 9,
            Self::DisplayP3 => 12,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CodedTransfer {
    Srgb,
    PerceptualQuantizer,
}

impl CodedTransfer {
    const fn code(self) -> u8 {
        match self {
            Self::Srgb => 13,
            Self::PerceptualQuantizer => 16,
        }
    }
}

const IDENTITY_MATRIX: u8 = 0;
const FULL_RANGE: u8 = 1;

enum PngColorChunk {
    Srgb,
    CodePoints {
        primaries: CodedPrimaries,
        transfer: CodedTransfer,
    },
}

impl PngColorChunk {
    fn describe<W: Write>(&self, encoder: &mut png::Encoder<'_, W>) {
        if let Self::Srgb = self {
            encoder.set_source_srgb(SrgbRenderingIntent::Perceptual);
        }
    }

    fn write<W: Write>(self, writer: &mut png::Writer<W>) -> Result<(), png::EncodingError> {
        match self {
            Self::Srgb => Ok(()),
            // https://www.w3.org/TR/png-3/#cICP-chunk
            Self::CodePoints {
                primaries,
                transfer,
            } => writer.write_chunk(
                png::chunk::cICP,
                &[
                    primaries.code(),
                    transfer.code(),
                    IDENTITY_MATRIX,
                    FULL_RANGE,
                ],
            ),
        }
    }
}

struct PngEncoding {
    encoded_as: OutputColorSpace,
    depth: PngSampleDepth,
    chunk: PngColorChunk,
}

impl PngEncoding {
    const fn of(space: OutputColorSpace) -> Self {
        match space {
            OutputColorSpace::SrgbRgba8 | OutputColorSpace::SrgbRgba8EncodedOnWrite => Self {
                encoded_as: OutputColorSpace::SrgbRgba8,
                depth: PngSampleDepth::Eight,
                chunk: PngColorChunk::Srgb,
            },
            OutputColorSpace::DisplayP3Rgba8 => Self {
                encoded_as: space,
                depth: PngSampleDepth::Eight,
                chunk: PngColorChunk::CodePoints {
                    primaries: CodedPrimaries::DisplayP3,
                    transfer: CodedTransfer::Srgb,
                },
            },
            OutputColorSpace::Rec2020PqRgb10A2
            | OutputColorSpace::ScRgbRgba16F
            | OutputColorSpace::WorkingRgba16F => Self {
                encoded_as: OutputColorSpace::Rec2020PqRgb10A2,
                depth: PngSampleDepth::Sixteen,
                chunk: PngColorChunk::CodePoints {
                    primaries: CodedPrimaries::Bt2020,
                    transfer: CodedTransfer::PerceptualQuantizer,
                },
            },
        }
    }
}

pub fn encode_png(image: &WorkingImage, space: OutputColorSpace) -> Result<Vec<u8>, PngWriteError> {
    let png = PngEncoding::of(space);
    let encoder = HostOutputEncoder::new(png.encoded_as);
    let extent = image.extent();
    let mut samples = Vec::new();
    for y in 0..extent.height() {
        for (x, &pixel) in (0..).zip(image.row(y)) {
            let pixel_channels = match png.depth {
                PngSampleDepth::Eight => encoder.encode_straight_pixel_dithered(pixel, x, y),
                PngSampleDepth::Sixteen => encoder.encode_straight_pixel(pixel),
            };
            for channel in pixel_channels {
                png.depth.append(channel, &mut samples)?;
            }
        }
    }
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, extent.width(), extent.height());
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(png.depth.bit_depth());
    png.chunk.describe(&mut encoder);
    let mut writer = encoder.write_header().map_err(PngWriteError::WritePng)?;
    png.chunk
        .write(&mut writer)
        .map_err(PngWriteError::WritePng)?;
    writer
        .write_image_data(&samples)
        .map_err(PngWriteError::WritePng)?;
    writer.finish().map_err(PngWriteError::WritePng)?;
    Ok(file)
}

#[cfg(test)]
mod tests;
