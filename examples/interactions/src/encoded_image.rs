// SPDX-License-Identifier: GPL-3.0-only
use lavashell::prelude::Image;
use lavashell_draw_image::{EncodedImage, ImageFileError};

pub fn encoded_image(bytes: &[u8]) -> Result<Image, ImageFileError> {
    let size = EncodedImage::read(bytes)?.size();
    Ok(Image::encoded(bytes, size.width, size.height))
}
