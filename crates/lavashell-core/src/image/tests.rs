// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const TWO_BY_ONE: PixelSize = PixelSize::new(2, 1);
const TRANSLUCENT_PAIR: [u8; 8] = [10, 20, 30, 40, 200, 150, 100, 255];

#[test]
fn pixels_of_the_declared_size_make_an_image_that_hands_them_back_as_rgba()
-> Result<(), PixelImageError> {
    for format in PixelFormat::ALL {
        let image = Image::from_pixels(TRANSLUCENT_PAIR, TWO_BY_ONE, format)?;
        assert_eq!(image.dimensions(), (2, 1));
        assert_eq!(
            image.content(),
            ImageContent::Pixels {
                pixels: &[[10, 20, 30, 40], [200, 150, 100, 255]],
                format,
            }
        );
    }
    Ok(())
}

#[test]
fn an_encoded_image_hands_back_its_file_bytes() {
    let image = Image::encoded([1_u8, 2, 3], 1, 1);
    assert_eq!(image.content(), ImageContent::EncodedFile(&[1, 2, 3]));
}

#[test]
fn a_side_of_zero_pixels_is_refused() {
    for size in [
        PixelSize::new(0, 1),
        PixelSize::new(1, 0),
        PixelSize::new(0, 0),
    ] {
        assert_eq!(
            Image::from_pixels(Vec::new(), size, PixelFormat::StraightSrgbRgba8).err(),
            Some(PixelImageError::NoPixels { size })
        );
    }
}

#[test]
fn bytes_short_of_or_beyond_four_per_pixel_are_refused() {
    for actual in [7, 9, 2] {
        let bytes = vec![0_u8; actual];
        assert_eq!(
            Image::from_pixels(bytes, TWO_BY_ONE, PixelFormat::StraightSrgbRgba8).err(),
            Some(PixelImageError::ByteCount {
                size: TWO_BY_ONE,
                expected: 8,
                actual,
            })
        );
    }
}

#[test]
fn a_size_whose_byte_count_exceeds_the_address_space_is_refused() {
    let size = PixelSize::new(u32::MAX, u32::MAX);
    assert_eq!(
        Image::from_pixels(Vec::new(), size, PixelFormat::StraightSrgbRgba8).err(),
        Some(PixelImageError::ByteCountOverflow { size })
    );
}

#[test]
fn a_premultiplied_color_above_its_alpha_is_refused_at_its_pixel() {
    let size = PixelSize::new(3, 2);
    let mut bytes = [0_u8; 24];
    bytes[4..8].copy_from_slice(&[0, 41, 0, 40]);
    assert_eq!(
        Image::from_pixels(bytes, size, PixelFormat::PremultipliedSrgbRgba8).err(),
        Some(PixelImageError::ColorAboveAlpha { x: 1, y: 0 })
    );
}

#[test]
fn a_straight_color_above_its_alpha_is_kept() -> Result<(), PixelImageError> {
    let format = PixelFormat::StraightSrgbRgba8;
    let image = Image::from_pixels([0, 41, 0, 40], PixelSize::new(1, 1), format)?;
    assert_eq!(
        image.content(),
        ImageContent::Pixels {
            pixels: &[[0, 41, 0, 40]],
            format,
        }
    );
    Ok(())
}

#[test]
fn an_image_equals_its_copies_and_no_image_made_from_the_same_pixels() -> Result<(), PixelImageError>
{
    let make = || Image::from_pixels(TRANSLUCENT_PAIR, TWO_BY_ONE, PixelFormat::StraightSrgbRgba8);
    let image = make()?;
    let copy = image.clone();
    assert_eq!(image, copy);
    assert_eq!(image.id(), copy.id());
    let twin = make()?;
    assert_ne!(image, twin);
    assert_ne!(image.id(), twin.id());
    Ok(())
}
