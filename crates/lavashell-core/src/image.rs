// SPDX-License-Identifier: GPL-3.0-only

mod fit;
mod pixels;
mod stream;

use crate::geometry::PixelSize;
use crate::unique_id::UniqueId;
pub use fit::{Anchor, ImageFit, ImageFrame, ImagePlacement};
pub use pixels::{PixelFormat, PixelImageError};
use std::fmt;
use std::sync::{Arc, Weak};
pub use stream::{StreamId, StreamImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ByteFormat {
    EncodedFile,
    Pixels(PixelFormat),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageContent<'image> {
    EncodedFile(&'image [u8]),
    Pixels {
        pixels: &'image [[u8; 4]],
        format: PixelFormat,
    },
}

#[derive(Clone)]
pub struct Image {
    id: UniqueId,
    width: u32,
    height: u32,
    bytes: Arc<[u8]>,
    byte_format: ByteFormat,
    decoded: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

impl Image {
    pub fn encoded(bytes: impl Into<Arc<[u8]>>, width: u32, height: u32) -> Self {
        Self {
            id: UniqueId::new(),
            width,
            height,
            bytes: bytes.into(),
            byte_format: ByteFormat::EncodedFile,
            decoded: None,
        }
    }

    pub fn from_pixels(
        bytes: impl Into<Arc<[u8]>>,
        size: PixelSize,
        format: PixelFormat,
    ) -> Result<Self, PixelImageError> {
        let bytes = bytes.into();
        pixels::check_pixels(&bytes, size, format)?;
        Ok(Self {
            id: UniqueId::new(),
            width: size.width,
            height: size.height,
            bytes,
            byte_format: ByteFormat::Pixels(format),
            decoded: None,
        })
    }

    #[must_use]
    pub fn with_backend_data<T: std::any::Any + Send + Sync>(mut self, decoded: T) -> Self {
        self.decoded = Some(Arc::new(decoded));
        self
    }

    #[must_use]
    pub fn backend_data<T: std::any::Any + Send + Sync>(&self) -> Option<&T> {
        self.decoded.as_ref()?.downcast_ref()
    }

    #[must_use]
    pub fn id(&self) -> UniqueId {
        self.id.clone()
    }

    #[must_use]
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[must_use]
    pub fn content(&self) -> ImageContent<'_> {
        match self.byte_format {
            ByteFormat::EncodedFile => ImageContent::EncodedFile(&self.bytes),
            ByteFormat::Pixels(format) => {
                let (pixels, _length_checked_by_from_pixels) = self.bytes.as_chunks();
                ImageContent::Pixels { pixels, format }
            }
        }
    }

    #[must_use]
    pub fn liveness(&self) -> ImageLiveness {
        ImageLiveness(Arc::downgrade(&self.bytes))
    }
}

#[derive(Clone, Debug)]
pub struct ImageLiveness(Weak<[u8]>);

impl ImageLiveness {
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Image")
            .field("id", &self.id)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("byte_format", &self.byte_format)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[cfg(test)]
mod tests;
