// SPDX-License-Identifier: GPL-3.0-only
use crate::error::ImageFileError;
use crate::samples::{srgb_working_image, straight_of_premultiplied};
use lavashell_draw::{PixelExtent, WorkingImage};

pub fn decode_premultiplied_srgb_bgra<'a>(
    extent: PixelExtent,
    rows: impl IntoIterator<Item = &'a [u8]>,
) -> Result<WorkingImage, ImageFileError> {
    let straight = (rows.into_iter())
        .flat_map(|row| row.as_chunks::<4>().0)
        .map(|&[blue, green, red, alpha]| straight_of_premultiplied([red, green, blue, alpha]));
    srgb_working_image(extent, straight)
}
