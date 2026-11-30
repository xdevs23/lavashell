// SPDX-License-Identifier: GPL-3.0-only
use crate::error::ImageFileError;
use crate::orientation::{Orientation, oriented, oriented_size};
use crate::samples::DecodedSamples;
use crate::{jpeg_file, png_file};
use lavashell_draw::WorkingImage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LargestImage {
    pub side: u32,
}

impl LargestImage {
    #[must_use]
    pub fn holds(self, size: ImageSize) -> bool {
        u64::from(size.width) * u64::from(size.height) <= u64::from(self.side).pow(2)
    }
}

// https://www.w3.org/TR/png-3/#5PNG-file-signature
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
// https://www.w3.org/Graphics/JPEG/itu-t81.pdf
const JPEG_START_OF_IMAGE: [u8; 2] = [0xff, 0xd8];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFileFormat {
    Png,
    Jpeg,
}

impl ImageFileFormat {
    #[must_use]
    pub const fn signature(self) -> &'static [u8] {
        match self {
            Self::Png => &PNG_SIGNATURE,
            Self::Jpeg => &JPEG_START_OF_IMAGE,
        }
    }

    fn of(bytes: &[u8]) -> Result<Self, ImageFileError> {
        if bytes.starts_with(Self::Png.signature()) {
            Ok(Self::Png)
        } else if bytes.starts_with(Self::Jpeg.signature()) {
            Ok(Self::Jpeg)
        } else {
            Err(ImageFileError::UnknownFormat)
        }
    }

    fn read_header(self, bytes: &[u8]) -> Result<ImageHeader, ImageFileError> {
        match self {
            Self::Png => png_file::read_header(bytes),
            Self::Jpeg => jpeg_file::read_header(bytes),
        }
    }

    fn decode_samples(self, bytes: &[u8]) -> Result<DecodedSamples, ImageFileError> {
        match self {
            Self::Png => png_file::decode_samples(bytes),
            Self::Jpeg => jpeg_file::decode_samples(bytes),
        }
    }
}

pub(crate) struct ImageHeader {
    pub stored: ImageSize,
    pub orientation: Orientation,
}

pub struct EncodedImage<'bytes> {
    bytes: &'bytes [u8],
    format: ImageFileFormat,
    header: ImageHeader,
}

impl<'bytes> EncodedImage<'bytes> {
    pub fn read(bytes: &'bytes [u8]) -> Result<Self, ImageFileError> {
        let format = ImageFileFormat::of(bytes)?;
        Ok(Self {
            bytes,
            format,
            header: format.read_header(bytes)?,
        })
    }

    #[must_use]
    pub fn size(&self) -> ImageSize {
        oriented_size(self.header.stored, self.header.orientation)
    }

    pub fn decode(
        &self,
        declared: ImageSize,
        largest: LargestImage,
    ) -> Result<WorkingImage, ImageFileError> {
        let stated = self.size();
        if declared != stated {
            return Err(ImageFileError::DeclaredSize { declared, stated });
        }
        if !largest.holds(stated) {
            return Err(ImageFileError::TooManyPixels {
                size: stated,
                largest,
            });
        }
        let samples = self.format.decode_samples(self.bytes)?;
        oriented(&samples.into_working()?, self.header.orientation)
    }
}
