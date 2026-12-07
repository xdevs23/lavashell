// SPDX-License-Identifier: GPL-3.0-only
use crate::host_output_encoder::{
    DitheredSrgbCodes, HostOutputEncoder, eight_bit_code, nearest_output_code, straight_alpha,
};
use crate::host_target::HostTarget;
use crate::last_pixel::LastPixel;
use crate::pixel_buffer::PixelStorage;
use lavashell_draw::{OutputColorSpace, PixelExtent, WorkingImage, WorkingPixel};
use png::{BitDepth, ColorType, Compression, SrgbRenderingIntent};
use std::io::Write;

#[derive(Debug, thiserror::Error)]
pub enum PngWriteError {
    #[error("the encoded value {value} has no sample code of the PNG image")]
    OutputCode { value: f64 },
    #[error("cannot write the PNG image")]
    WritePng(#[source] png::EncodingError),
}

#[derive(Clone, Copy, Debug)]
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

    fn samples(
        self,
        image: &WorkingImage,
        encoder: HostOutputEncoder,
    ) -> Result<Vec<u8>, PngWriteError> {
        match self {
            Self::Eight => eight_bit_samples(image, encoder, |_, _| None),
            Self::Sixteen => sixteen_bit_samples(image, encoder),
        }
    }
}

fn eight_bit_samples(
    image: &WorkingImage,
    encoder: HostOutputEncoder,
    stored_codes: impl Fn(usize, WorkingPixel) -> Option<[u8; 4]>,
) -> Result<Vec<u8>, PngWriteError> {
    let codes = DitheredSrgbCodes::get().map_err(|value| PngWriteError::OutputCode { value })?;
    let mut samples = Vec::with_capacity(image.pixels().len() * size_of::<[u8; 4]>());
    let mut last = LastPixel::new();
    let extent = image.extent();
    for y in 0..extent.height() {
        let pixels = (0..).zip(image.row(y)).zip(extent.row_offsets(y));
        for ((x, &pixel), index) in pixels {
            let table_codes = || {
                let straight = last.try_derived(pixel, |pixel| {
                    Ok::<_, PngWriteError>((
                        encoder.straight_output(pixel),
                        eight_bit_alpha(pixel)?,
                    ))
                })?;
                eight_bit_pixel_codes(codes, straight, x, y)
            };
            let pixel_codes = stored_codes(index, pixel).map_or_else(table_codes, Ok)?;
            samples.extend_from_slice(&pixel_codes);
        }
    }
    Ok(samples)
}

fn eight_bit_pixel_codes(
    codes: &DitheredSrgbCodes,
    ([red, green, blue], alpha): ([f64; 3], u8),
    x: u32,
    y: u32,
) -> Result<[u8; 4], PngWriteError> {
    let code = |channel: f64| {
        (codes.code(channel, x, y)).ok_or(PngWriteError::OutputCode { value: channel })
    };
    Ok([code(red)?, code(green)?, code(blue)?, alpha])
}

fn eight_bit_alpha(pixel: WorkingPixel) -> Result<u8, PngWriteError> {
    let alpha = straight_alpha(pixel);
    eight_bit_code(alpha).ok_or(PngWriteError::OutputCode { value: alpha })
}

fn sixteen_bit_samples(
    image: &WorkingImage,
    encoder: HostOutputEncoder,
) -> Result<Vec<u8>, PngWriteError> {
    let mut samples = Vec::with_capacity(image.pixels().len() * size_of::<[u16; 4]>());
    let mut last = LastPixel::new();
    for &pixel in image.pixels() {
        let codes = last.try_derived(pixel, |pixel| {
            sixteen_bit_codes(encoder.encode_straight_pixel(pixel))
        })?;
        for code in codes {
            samples.extend_from_slice(&code.to_be_bytes());
        }
    }
    Ok(samples)
}

fn sixteen_bit_codes(encoded: [f64; 4]) -> Result<[u16; 4], PngWriteError> {
    let mut codes = [0; 4];
    for (code, value) in codes.iter_mut().zip(encoded) {
        *code = nearest_output_code(value, u16::MAX).ok_or(PngWriteError::OutputCode { value })?;
    }
    Ok(codes)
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

#[derive(Clone, Copy, Debug)]
enum PngColorChunk {
    Srgb,
    CodePoints {
        primaries: CodedPrimaries,
        transfer: CodedTransfer,
    },
}

impl PngColorChunk {
    fn describe<W: Write>(self, encoder: &mut png::Encoder<'_, W>) {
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

#[derive(Clone, Copy, Debug)]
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

    fn write(self, extent: PixelExtent, samples: &[u8]) -> Result<Vec<u8>, PngWriteError> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, extent.width(), extent.height());
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(self.depth.bit_depth());
        encoder.set_compression(Compression::Fast);
        self.chunk.describe(&mut encoder);
        let mut writer = encoder.write_header().map_err(PngWriteError::WritePng)?;
        (self.chunk.write(&mut writer)).map_err(PngWriteError::WritePng)?;
        (writer.write_image_data(samples)).map_err(PngWriteError::WritePng)?;
        writer.finish().map_err(PngWriteError::WritePng)?;
        Ok(file)
    }
}

#[derive(Debug)]
pub struct PngPixels {
    extent: PixelExtent,
    png: PngEncoding,
    samples: Vec<u8>,
}

impl PngPixels {
    pub fn of_image(image: &WorkingImage, space: OutputColorSpace) -> Result<Self, PngWriteError> {
        let png = PngEncoding::of(space);
        let samples = png
            .depth
            .samples(image, HostOutputEncoder::new(png.encoded_as))?;
        Ok(Self {
            extent: image.extent(),
            png,
            samples,
        })
    }

    pub fn of_target(target: &HostTarget, space: OutputColorSpace) -> Result<Self, PngWriteError> {
        let png = PngEncoding::of(space);
        let encoder = HostOutputEncoder::new(png.encoded_as);
        let working = target.working();
        match (png.depth, target.output().storage()) {
            (PngSampleDepth::Eight, PixelStorage::Rgba8(stored)) if target.encoder() == encoder => {
                let samples = eight_bit_samples(working, encoder, |index, pixel| {
                    if encoder.writes_straight_codes(pixel) {
                        stored.get(index).copied()
                    } else {
                        None
                    }
                })?;
                Ok(Self {
                    extent: working.extent(),
                    png,
                    samples,
                })
            }
            _ => Self::of_image(working, space),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, PngWriteError> {
        self.png.write(self.extent, &self.samples)
    }
}

pub fn encode_png(image: &WorkingImage, space: OutputColorSpace) -> Result<Vec<u8>, PngWriteError> {
    PngPixels::of_image(image, space)?.encode()
}

#[cfg(test)]
mod tests;
