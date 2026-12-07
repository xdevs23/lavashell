// SPDX-License-Identifier: GPL-3.0-only
use super::{TestError, pixels_around_every_code, written_png};
use crate::host_target::HostTarget;
use crate::png_writing::{PngPixels, encode_png};
use lavashell_draw::{OutputColorSpace, PixelRange, WorkingImage, WorkingPixel};

const LARGEST_CHANNEL_EVERY_OUTPUT_HOLDS: f64 = 4096.0;

fn pixels_a_target_can_hold() -> Result<WorkingImage, TestError> {
    let image = pixels_around_every_code()?;
    let held = (image.pixels().iter()).map(|pixel| {
        WorkingPixel::new((pixel.channels()).map(|channel| {
            channel.clamp(
                -LARGEST_CHANNEL_EVERY_OUTPUT_HOLDS,
                LARGEST_CHANNEL_EVERY_OUTPUT_HOLDS,
            )
        }))
    });
    Ok(WorkingImage::from_pixels(
        image.extent(),
        held.collect::<Result<_, _>>()?,
    )?)
}

fn target_holding(image: &WorkingImage, space: OutputColorSpace) -> Result<HostTarget, TestError> {
    let extent = image.extent();
    let mut target = HostTarget::new(extent, space);
    let everything = PixelRange {
        columns: 0..extent.width(),
        rows: 0..extent.height(),
    };
    target.store_region(image, &everything)?;
    Ok(target)
}

#[test]
fn a_png_of_a_target_is_the_png_of_its_working_pixels_in_every_pair_of_spaces()
-> Result<(), TestError> {
    let image = pixels_a_target_can_hold()?;
    for target_space in OutputColorSpace::ALL {
        let target = target_holding(&image, target_space)?;
        for png_space in OutputColorSpace::ALL {
            let of_target = PngPixels::of_target(&target, png_space)?.encode()?;
            let of_working = encode_png(target.working(), png_space)?;
            assert!(
                of_target == of_working,
                "target {target_space:?}, PNG {png_space:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn an_opaque_pixel_of_an_8_bit_target_stores_the_code_of_its_png_sample() -> Result<(), TestError> {
    let image = pixels_a_target_can_hold()?;
    for space in [
        OutputColorSpace::SrgbRgba8,
        OutputColorSpace::DisplayP3Rgba8,
    ] {
        let target = target_holding(&image, space)?;
        let written = written_png(&encode_png(target.working(), space)?)?;
        let (png_pixels, partial) = written.samples.as_chunks::<4>();
        assert_eq!(partial, []);
        let extent = image.extent();
        let mut opaque_pixels = 0;
        for y in 0..extent.height() {
            for x in (0..extent.width()).filter(|&x| target.working().pixel(x, y).alpha() >= 1.0) {
                let png_pixel = png_pixels.get(extent.pixel_index(x, y));
                assert_eq!(
                    png_pixel,
                    Some(&target.output().pixel_rgba8(x, y)?),
                    "{space:?}"
                );
                opaque_pixels += 1;
            }
        }
        assert!(opaque_pixels > 0, "{space:?}");
    }
    Ok(())
}
