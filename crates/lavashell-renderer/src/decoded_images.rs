// SPDX-License-Identifier: GPL-3.0-only
#[cfg(test)]
mod tests;

use crate::failure::DrawFailure;
use lavashell_core::image::{ImageContent, ImageLiveness};
use lavashell_core::prelude::{Image, PixelFormat};
use lavashell_core::unique_id::UniqueId;
use lavashell_draw::{DrawError, ImageHandle, LARGEST_FRAMEBUFFER_PX, PixelExtent, WorkingImage};
use lavashell_draw_image::{
    EncodedImage, ImageFileError, ImageSize, LargestImage, decode_premultiplied_srgb_rgba,
    decode_straight_srgb_rgba,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ImageDecodeError {
    #[error(transparent)]
    File(#[from] ImageFileError),
    #[error("the pixels of the image exceed the largest image the renderer draws")]
    PixelExtent(#[source] DrawError),
    #[error("the process has used up its image ids")]
    IdsUsedUp,
}

impl ImageDecodeError {
    pub const fn failure(&self) -> DrawFailure {
        match self {
            Self::File(ImageFileError::DeclaredSize { .. }) => DrawFailure::ImageSize,
            Self::File(ImageFileError::TooManyPixels { .. }) | Self::PixelExtent(_) => {
                DrawFailure::ImagePixels
            }
            Self::File(_) => DrawFailure::ImageUndecodable,
            Self::IdsUsedUp => DrawFailure::ImageIds,
        }
    }
}

struct DecodedImage {
    liveness: ImageLiveness,
    handle: ImageHandle,
}

#[derive(Default)]
pub(crate) struct DecodedImages(RefCell<HashMap<UniqueId, DecodedImage>>);

impl DecodedImages {
    pub fn handle_of(&self, image: &Image) -> Result<ImageHandle, ImageDecodeError> {
        match self.0.borrow_mut().entry(image.id()) {
            Entry::Occupied(decoded) => Ok(decoded.get().handle.clone()),
            Entry::Vacant(undecoded) => {
                let decoded = undecoded.insert(DecodedImage {
                    liveness: image.liveness(),
                    handle: decode(image)?,
                });
                Ok(decoded.handle.clone())
            }
        }
    }

    pub fn forget_dropped(&mut self) {
        (self.0.get_mut()).retain(|_, decoded| decoded.liveness.is_alive());
    }
}

fn decode(image: &Image) -> Result<ImageHandle, ImageDecodeError> {
    let (width, height) = image.dimensions();
    let pixels = match image.content() {
        ImageContent::EncodedFile(bytes) => decode_file(bytes, ImageSize { width, height })?,
        ImageContent::Pixels { pixels, format } => {
            let extent = PixelExtent::new(width, height).map_err(ImageDecodeError::PixelExtent)?;
            decode_pixels(extent, pixels, format)?
        }
    };
    ImageHandle::new(Arc::new(pixels)).ok_or(ImageDecodeError::IdsUsedUp)
}

fn decode_file(bytes: &[u8], declared: ImageSize) -> Result<WorkingImage, ImageFileError> {
    let largest = LargestImage {
        side: LARGEST_FRAMEBUFFER_PX,
    };
    EncodedImage::read(bytes)?.decode(declared, largest)
}

fn decode_pixels(
    extent: PixelExtent,
    pixels: &[[u8; 4]],
    format: PixelFormat,
) -> Result<WorkingImage, ImageFileError> {
    match format {
        PixelFormat::StraightSrgbRgba8 => decode_straight_srgb_rgba(extent, pixels),
        PixelFormat::PremultipliedSrgbRgba8 => decode_premultiplied_srgb_rgba(extent, pixels),
    }
}
