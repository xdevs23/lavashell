// SPDX-License-Identifier: GPL-3.0-only
use super::captured_frames::capturing;
use super::*;
use lavashell_core::prelude::{Image, ImageFit};
use lavashell_core::scene::tree::{Content, ImageLeaf};
use lavashell_draw::{OutputColorSpace, PixelExtent, WorkingColor, WorkingImage, WorkingPixel};
use lavashell_draw_image::{EncodedImage, LargestImage};
use lavashell_test_draw_reference::{HostOutputEncoder, encode_png};
use lavashell_test_fixtures::tree_of_leaves;

const IMAGE_SIDE: u32 = 8;
const IMAGE_COLOR: [u8; 3] = [48, 96, 144];
const ORDERED_DITHER_IN_CODES: f64 = 0.5;
const ROUNDING_TO_A_CODE: f64 = 0.5;
const HALF_FLOAT_RELATIVE_ERROR: f64 = 1.0 / 2048.0;

fn png_of_one_color() -> Result<Vec<u8>, TestError> {
    let [red, green, blue] = IMAGE_COLOR;
    let color = WorkingColor::from_srgb_u8(red, green, blue, u8::MAX).to_premultiplied();
    let extent = PixelExtent::new(IMAGE_SIDE, IMAGE_SIDE)?;
    let pixels = vec![color; usize::try_from(IMAGE_SIDE * IMAGE_SIDE)?];
    let image = WorkingImage::from_pixels(extent, pixels)?;
    Ok(encode_png(&image, OutputColorSpace::SrgbRgba8)?)
}

fn decoded(png: &[u8]) -> Result<WorkingImage, TestError> {
    let encoded = EncodedImage::read(png)?;
    let largest = LargestImage {
        side: WIDTH.max(HEIGHT),
    };
    Ok(encoded.decode(encoded.size(), largest)?)
}

fn srgb_codes_of(pixel: WorkingPixel) -> [f64; 4] {
    (HostOutputEncoder::new(OutputColorSpace::SrgbRgba8))
        .encode_straight_pixel_dithered(pixel, 0, 0)
        .map(|channel| channel * f64::from(u8::MAX))
}

#[test]
fn a_frame_drawn_on_the_gpu_exports_as_a_png_of_the_image_it_shows() -> Result<(), TestError> {
    let output = OutputRequest::new(OutputProfile::Srgb, Precision::Eight);
    let mut state = RendererState::<NoControl>::new(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup(),
    )?;
    let captured = capturing(&mut state, &registered())?;
    state.attach(Attach {
        surface: surface()?,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output,
        hdr_metadata: None,
        control: NoControl,
    })?;
    let whole = Rect::new(
        Dp::new(0.0),
        Dp::new(0.0),
        Dp::new(f64::from(WIDTH)),
        Dp::new(f64::from(HEIGHT)),
    );
    let image = Image::encoded(png_of_one_color()?, IMAGE_SIDE, IMAGE_SIDE);
    let shown = ImageLeaf::fitted(image, whole, ImageFit::Stretch, whole.size());
    let snapshot = tree_of_leaves([Content::Image(shown)])?.snapshot();
    let surface_state = SurfaceState::default();
    let drawn = state.draw(surface()?, frame(1, &surface_state), &snapshot)?;
    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    let working = captured.last()?;
    let exported = decoded(&encode_png(&working, OutputColorSpace::SrgbRgba8)?)?;
    let [red, green, blue] = IMAGE_COLOR;
    let expected = [red, green, blue, u8::MAX].map(f64::from);
    for (index, &pixel) in exported.pixels().iter().enumerate() {
        let codes = srgb_codes_of(pixel);
        let near = (codes.iter().zip(expected)).all(|(code, expected)| {
            (code - expected).abs()
                <= ORDERED_DITHER_IN_CODES
                    + ROUNDING_TO_A_CODE
                    + expected * HALF_FLOAT_RELATIVE_ERROR
        });
        assert!(near, "pixel {index}: {codes:?} is not near {expected:?}");
    }
    Ok(())
}
