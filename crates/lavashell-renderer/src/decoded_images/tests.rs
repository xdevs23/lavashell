// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{DrawError, OutputColorSpace, PixelExtent, WorkingColor, WorkingImage};
use lavashell_draw_image::encode_png;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    File(#[from] ImageFileError),
    #[error(transparent)]
    Decode(#[from] ImageDecodeError),
}

fn png_image() -> Result<Image, TestError> {
    let blue = WorkingColor::from_srgb_u8(48, 96, 144, 255).to_premultiplied();
    let pixels = WorkingImage::from_pixels(PixelExtent::new(2, 1)?, vec![blue; 2])?;
    let png = encode_png(&pixels, OutputColorSpace::SrgbRgba8)?;
    Ok(Image::encoded(png, 2, 1))
}

#[test]
fn an_image_decodes_once_while_frames_draw_it() -> Result<(), TestError> {
    let images = DecodedImages::default();
    let image = png_image()?;
    assert_eq!(
        images.handle_of(&image)?.id(),
        images.handle_of(&image)?.id()
    );
    Ok(())
}

#[test]
fn a_decoded_image_stays_while_a_copy_lives_and_goes_once_every_copy_is_dropped()
-> Result<(), TestError> {
    let mut images = DecodedImages::default();
    let image = png_image()?;
    let first = images.handle_of(&image)?.id();
    let copy = image.clone();
    drop(image);
    images.forget_dropped();
    assert_eq!(images.handle_of(&copy)?.id(), first);
    drop(copy);
    images.forget_dropped();
    assert!(images.0.borrow().is_empty());
    Ok(())
}
