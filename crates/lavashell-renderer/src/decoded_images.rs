// SPDX-License-Identifier: GPL-3.0-only
#[cfg(test)]
mod tests;

use crate::failure::DrawFailure;
use lavashell_core::prelude::Image;
use lavashell_core::unique_id::UniqueId;
use lavashell_draw::{ImageHandle, LARGEST_FRAMEBUFFER_PX};
use lavashell_draw_image::{EncodedImage, ImageFileError, ImageSize, LargestImage};
use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Weak};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ImageDecodeError {
    #[error(transparent)]
    File(#[from] ImageFileError),
    #[error("the process has used up its image ids")]
    IdsUsedUp,
}

impl ImageDecodeError {
    pub const fn failure(&self) -> DrawFailure {
        match self {
            Self::File(ImageFileError::DeclaredSize { .. }) => DrawFailure::ImageSize,
            Self::File(ImageFileError::TooManyPixels { .. }) => DrawFailure::ImagePixels,
            Self::File(_) => DrawFailure::ImageUndecodable,
            Self::IdsUsedUp => DrawFailure::ImageIds,
        }
    }
}

struct DecodedImage {
    bytes: Weak<[u8]>,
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
                    bytes: Arc::downgrade(image.data()),
                    handle: decode(image)?,
                });
                Ok(decoded.handle.clone())
            }
        }
    }

    pub fn forget_dropped(&mut self) {
        (self.0.get_mut()).retain(|_, decoded| decoded.bytes.strong_count() > 0);
    }
}

fn decode(image: &Image) -> Result<ImageHandle, ImageDecodeError> {
    let (width, height) = image.dimensions();
    let largest = LargestImage {
        side: LARGEST_FRAMEBUFFER_PX,
    };
    let pixels = EncodedImage::read(image.bytes())?.decode(ImageSize { width, height }, largest)?;
    ImageHandle::new(Arc::new(pixels)).ok_or(ImageDecodeError::IdsUsedUp)
}
