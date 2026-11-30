// SPDX-License-Identifier: GPL-3.0-only
use crate::error::ImageFileError;
use crate::samples::encoded_pixels;
use lavashell_draw::{ColorPrimaries, PixelExtent, TransferFunction, UnitInterval, WorkingImage};

pub fn decode_premultiplied_srgb_bgra<'a>(
    extent: PixelExtent,
    rows: impl IntoIterator<Item = &'a [u8]>,
) -> Result<WorkingImage, ImageFileError> {
    let straight = (rows.into_iter())
        .flat_map(|row| row.as_chunks::<4>().0)
        .map(|&[blue, green, red, alpha]| {
            let straight = |premultiplied: u8| f64::from(premultiplied) / f64::from(alpha.max(1));
            [
                straight(red),
                straight(green),
                straight(blue),
                UnitInterval::from_byte(alpha).get(),
            ]
        });
    let pixels = encoded_pixels(ColorPrimaries::Srgb, TransferFunction::Srgb, straight)
        .map_err(|source| ImageFileError::WorkingColor { source })?;
    WorkingImage::from_pixels(extent, pixels)
        .map_err(|source| ImageFileError::DecodedSampleCount { source })
}
