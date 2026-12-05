// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_surfaces::TestSurface;
use lavashell_core::prelude::PixelImageError;
use lavashell_draw::{OutputColorSpace, WorkingColor};
use lavashell_test_draw_reference::{PngWriteError, encode_png};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    File(#[from] ImageFileError),
    #[error(transparent)]
    WritePng(#[from] PngWriteError),
    #[error(transparent)]
    Decode(#[from] ImageDecodeError),
    #[error(transparent)]
    Pixels(#[from] PixelImageError),
}

const BLUE: [u8; 4] = [48, 96, 144, 255];

fn png_image() -> Result<Image, TestError> {
    let [red, green, blue, alpha] = BLUE;
    let blue = WorkingColor::from_srgb_u8(red, green, blue, alpha).to_premultiplied();
    let pixels = WorkingImage::from_pixels(PixelExtent::new(2, 1)?, vec![blue; 2])?;
    let png = encode_png(&pixels, OutputColorSpace::SrgbRgba8)?;
    Ok(Image::encoded(png, 2, 1))
}

fn pixel_image() -> Result<Image, TestError> {
    Ok(Image::from_pixels(
        [BLUE, BLUE].as_flattened(),
        TestSurface::new(2, 1).pixel_size(),
        PixelFormat::StraightSrgbRgba8,
    )?)
}

fn each_kind_of_image() -> Result<[Image; 2], TestError> {
    Ok([png_image()?, pixel_image()?])
}

#[test]
fn an_image_decodes_once_while_frames_draw_it() -> Result<(), TestError> {
    for image in each_kind_of_image()? {
        let images = DecodedImages::default();
        assert_eq!(
            images.handle_of(&image)?.id(),
            images.handle_of(&image)?.id()
        );
    }
    Ok(())
}

#[test]
fn a_decoded_image_stays_while_a_copy_lives_and_goes_once_every_copy_is_dropped()
-> Result<(), TestError> {
    for image in each_kind_of_image()? {
        let mut images = DecodedImages::default();
        let first = images.handle_of(&image)?.id();
        let copy = image.clone();
        drop(image);
        images.forget_dropped();
        assert_eq!(images.handle_of(&copy)?.id(), first);
        drop(copy);
        images.forget_dropped();
        assert!(images.0.borrow().is_empty());
    }
    Ok(())
}
