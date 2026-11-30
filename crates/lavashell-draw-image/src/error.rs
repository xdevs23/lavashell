// SPDX-License-Identifier: GPL-3.0-only
use crate::encoded::{ImageSize, LargestImage};
use lavashell_draw::DrawError;
use std::{error, fmt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedPngSamples {
    Indexed,
    BitsPerSample(u8),
}

#[derive(Debug)]
pub enum ImageFileError {
    UnknownFormat,
    ReadPng {
        source: png::DecodingError,
    },
    ReadJpeg {
        source: zune_jpeg::errors::DecodeErrors,
    },
    MissingJpegHeader,
    UnsupportedPngLayout(UnsupportedPngSamples),
    SampleCountOverflow {
        size: ImageSize,
    },
    DeclaredSize {
        declared: ImageSize,
        stated: ImageSize,
    },
    TooManyPixels {
        size: ImageSize,
        largest: LargestImage,
    },
    Extent {
        source: DrawError,
    },
    DecodedSampleCount {
        source: DrawError,
    },
    ReadProfile {
        source: moxcms::CmsError,
    },
    NarrowRangeCodePoints,
    UnsupportedCodePoints {
        primaries: u8,
        transfer: u8,
        source: moxcms::CmsError,
    },
    ConvertProfile {
        source: moxcms::CmsError,
    },
    WorkingColor {
        source: DrawError,
    },
    OutputCode {
        value: f64,
    },
    WritePng {
        source: png::EncodingError,
    },
}

impl fmt::Display for ImageFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => {
                write!(f, "the bytes start with neither a PNG nor a JPEG signature")
            }
            Self::ReadPng { .. } => write!(f, "cannot read the PNG image"),
            Self::ReadJpeg { .. } => write!(f, "cannot read the JPEG image"),
            Self::MissingJpegHeader => {
                write!(f, "the JPEG decoder read the header but gives no size")
            }
            Self::UnsupportedPngLayout(UnsupportedPngSamples::Indexed) => write!(
                f,
                "the PNG decoder gives palette indices, which no image of working color is made \
                 from"
            ),
            Self::UnsupportedPngLayout(UnsupportedPngSamples::BitsPerSample(bits)) => write!(
                f,
                "the PNG decoder gives samples of {bits} bits, which no image of working color is \
                 made from"
            ),
            Self::SampleCountOverflow { size } => write!(
                f,
                "the samples of an image of {} by {} pixels do not fit in memory",
                size.width, size.height
            ),
            Self::DeclaredSize { declared, stated } => write!(
                f,
                "the image is declared {} by {} pixels while its header states {} by {}",
                declared.width, declared.height, stated.width, stated.height
            ),
            Self::TooManyPixels { size, largest } => write!(
                f,
                "the image has {} by {} pixels, more than a square image of {} pixels a side",
                size.width, size.height, largest.side
            ),
            Self::Extent { .. } => write!(f, "the image is larger than any drawn image"),
            Self::DecodedSampleCount { .. } => {
                write!(f, "the decoded pixels of the image do not fill its size")
            }
            Self::ReadProfile { .. } => {
                write!(f, "cannot read the color profile embedded in the image")
            }
            Self::NarrowRangeCodePoints => write!(
                f,
                "the cICP chunk names narrow-range samples, which no working colour is converted \
                 from"
            ),
            Self::UnsupportedCodePoints {
                primaries,
                transfer,
                ..
            } => write!(
                f,
                "the cICP chunk names colour primaries {primaries} and transfer {transfer}, which \
                 no working colour is converted from"
            ),
            Self::ConvertProfile { .. } => write!(
                f,
                "cannot convert the colors of the embedded profile into working color"
            ),
            Self::WorkingColor { .. } => {
                write!(
                    f,
                    "a color of the image lies outside the working color range"
                )
            }
            Self::OutputCode { value } => {
                write!(
                    f,
                    "the encoded value {value} has no sample code of the PNG image"
                )
            }
            Self::WritePng { .. } => write!(f, "cannot write the PNG image"),
        }
    }
}

impl error::Error for ImageFileError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::ReadPng { source } => Some(source),
            Self::ReadJpeg { source } => Some(source),
            Self::Extent { source }
            | Self::DecodedSampleCount { source }
            | Self::WorkingColor { source } => Some(source),
            Self::ReadProfile { source }
            | Self::ConvertProfile { source }
            | Self::UnsupportedCodePoints { source, .. } => Some(source),
            Self::WritePng { source } => Some(source),
            Self::UnknownFormat
            | Self::MissingJpegHeader
            | Self::UnsupportedPngLayout(_)
            | Self::SampleCountOverflow { .. }
            | Self::DeclaredSize { .. }
            | Self::TooManyPixels { .. }
            | Self::NarrowRangeCodePoints
            | Self::OutputCode { .. } => None,
        }
    }
}
