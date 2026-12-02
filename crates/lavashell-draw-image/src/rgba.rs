// SPDX-License-Identifier: GPL-3.0-only
use crate::error::ImageFileError;
use crate::samples::{EncodedSamples, srgb_working_image, straight_of_premultiplied};
use lavashell_draw::{PixelExtent, WorkingImage};

pub fn decode_straight_srgb_rgba(
    extent: PixelExtent,
    pixels: &[[u8; 4]],
) -> Result<WorkingImage, ImageFileError> {
    EncodedSamples::SRGB_RGBA_BYTES.decode(extent, pixels.as_flattened())
}

pub fn decode_premultiplied_srgb_rgba(
    extent: PixelExtent,
    pixels: &[[u8; 4]],
) -> Result<WorkingImage, ImageFileError> {
    srgb_working_image(
        extent,
        pixels.iter().copied().map(straight_of_premultiplied),
    )
}

#[cfg(test)]
mod tests;
