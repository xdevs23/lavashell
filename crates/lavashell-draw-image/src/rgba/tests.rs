// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{EncodedImage, ImageSize, LargestImage};
use lavashell_draw::{DrawError, WorkingColor, WorkingPixel};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Image(#[from] ImageFileError),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Write(#[from] png::EncodingError),
}

const TRANSLUCENT_SQUARE: [[u8; 4]; 4] = [
    [48, 96, 144, 255],
    [200, 40, 30, 128],
    [20, 90, 220, 1],
    [255, 255, 255, 0],
];

fn srgb([red, green, blue, alpha]: [u8; 4]) -> WorkingPixel {
    WorkingColor::from_srgb_u8(red, green, blue, alpha).to_premultiplied()
}

fn png_of(pixels: &[[u8; 4]], size: ImageSize) -> Result<Vec<u8>, TestError> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, size.width, size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels.as_flattened())?;
    writer.finish()?;
    Ok(file)
}

#[test]
fn straight_rgba_decodes_to_the_premultiplied_working_colour_of_each_pixel() -> Result<(), TestError>
{
    let image = decode_straight_srgb_rgba(PixelExtent::new(2, 2)?, &TRANSLUCENT_SQUARE)?;
    assert_eq!(image.extent(), PixelExtent::new(2, 2)?);
    assert_eq!(image.pixels(), TRANSLUCENT_SQUARE.map(srgb));
    Ok(())
}

#[test]
fn straight_rgba_decodes_to_the_pixels_of_a_png_of_the_same_samples() -> Result<(), TestError> {
    let size = ImageSize {
        width: 2,
        height: 2,
    };
    let png = png_of(&TRANSLUCENT_SQUARE, size)?;
    let from_png = EncodedImage::read(&png)?.decode(size, LargestImage { side: 2 })?;
    let from_pixels = decode_straight_srgb_rgba(PixelExtent::new(2, 2)?, &TRANSLUCENT_SQUARE)?;
    assert_eq!(from_pixels, from_png);
    Ok(())
}

#[test]
fn premultiplied_rgba_decodes_like_the_straight_colour_it_was_multiplied_from()
-> Result<(), TestError> {
    let third_of_full = 85;
    let premultiplied = [[10, 20, 85, third_of_full], [0, 0, 0, third_of_full]];
    let straight = [[30, 60, 255, third_of_full], [0, 0, 0, third_of_full]];
    let extent = PixelExtent::new(2, 1)?;
    assert_eq!(
        decode_premultiplied_srgb_rgba(extent, &premultiplied)?,
        decode_straight_srgb_rgba(extent, &straight)?
    );
    Ok(())
}

#[test]
fn opaque_premultiplied_rgba_is_its_straight_colour_and_zero_alpha_is_transparent()
-> Result<(), TestError> {
    let pixels = [[48, 96, 144, 255], [0, 0, 0, 0]];
    let image = decode_premultiplied_srgb_rgba(PixelExtent::new(2, 1)?, &pixels)?;
    assert_eq!(image.pixels(), [srgb(pixels[0]), WorkingPixel::TRANSPARENT]);
    Ok(())
}

#[test]
fn pixels_that_do_not_fill_the_extent_fail_as_a_sample_count() -> Result<(), TestError> {
    let extent = PixelExtent::new(2, 2)?;
    assert!(matches!(
        decode_straight_srgb_rgba(extent, &TRANSLUCENT_SQUARE[..3]),
        Err(ImageFileError::DecodedSampleCount { .. })
    ));
    Ok(())
}
