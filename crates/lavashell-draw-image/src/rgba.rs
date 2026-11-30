// SPDX-License-Identifier: GPL-3.0-only
use crate::error::ImageFileError;
use crate::samples::{srgb_working_image, straight_of_premultiplied};
use lavashell_draw::{PixelExtent, UnitInterval, WorkingImage};

pub fn decode_straight_srgb_rgba(
    extent: PixelExtent,
    pixels: &[[u8; 4]],
) -> Result<WorkingImage, ImageFileError> {
    let straight =
        (pixels.iter()).map(|pixel| pixel.map(|sample| UnitInterval::from_byte(sample).get()));
    srgb_working_image(extent, straight)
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
