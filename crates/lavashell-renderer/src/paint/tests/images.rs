// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::DrawFailure;
use crate::test_surfaces::TestSurface;
use lavashell_core::scene::ChangeSink;
use lavashell_core::scene::tree::{ImageLeaf, LeafContent, NamespaceIds, StreamLeaf};
use lavashell_draw::{
    ColorPrimaries, ExternalAlpha, ExternalColor, ImageBrush, ImageHandle, ImageId, ImageSampling,
    ImageSource, LARGEST_FRAMEBUFFER_PX, PixelRect, SampledTransfer, WorkingColor, WorkingImage,
};
use lavashell_draw_image::{EncodedImage, LargestImage};
use lavashell_test_draw_reference::{ExternalPixels, PngWriteError, SampledImage, encode_png};

const SIDE: u32 = 72;
const BLUE: [u8; 3] = [48, 96, 144];

struct EncodedPattern {
    png: Arc<[u8]>,
    image: Image,
    decoded: WorkingImage,
}

#[derive(Debug, thiserror::Error)]
enum EncodedFixtureError {
    #[error(transparent)]
    Test(#[from] TestError),
    #[error(transparent)]
    WritePng(#[from] PngWriteError),
    #[error(transparent)]
    Drawing(#[from] lavashell_draw::DrawError),
}

fn pattern(width: u32, height: u32) -> Result<EncodedPattern, EncodedFixtureError> {
    let png: Arc<[u8]> =
        encode_png(&pattern_pixels(width, height)?, OutputColorSpace::SrgbRgba8)?.into();
    Ok(decoded_pattern(png, width, height)?)
}

fn pattern_pixels(width: u32, height: u32) -> Result<WorkingImage, TestError> {
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let channel = |position: u32, side: u32| u8::try_from(position * 255 / side);
            Ok(
                WorkingColor::from_srgb_u8(channel(x, width)?, channel(y, height)?, 90, 255)
                    .to_premultiplied(),
            )
        })
        .collect::<Result<Vec<_>, TestError>>()?;
    Ok(WorkingImage::from_pixels(
        PixelExtent::new(width, height)?,
        pixels,
    )?)
}

fn decoded_pattern(png: Arc<[u8]>, width: u32, height: u32) -> Result<EncodedPattern, TestError> {
    let encoded = EncodedImage::read(&png)?;
    let largest = LargestImage {
        side: width.max(height),
    };
    Ok(EncodedPattern {
        decoded: encoded.decode(encoded.size(), largest)?,
        image: Image::encoded(Arc::clone(&png), width, height),
        png,
    })
}

fn side() -> Size {
    Size::new(Dp::new(f64::from(SIDE)), Dp::new(f64::from(SIDE)))
}

fn image_leaf(id: u64, image: &Image, destination: Rect, fit: ImageFit) -> Change {
    let leaf = ImageLeaf::fitted(image.clone(), destination, fit, side());
    insert(id, None, 0, Node::Leaf(Content::Image(leaf)))
}

fn screen_showing(image: &Image, destination: Rect, fit: ImageFit) -> Result<Screen, TestError> {
    let mut screen = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    screen.paint_all(&tree([image_leaf(1, image, destination, fit)])?)?;
    Ok(screen)
}

fn decoded_source(
    decoded: WorkingImage,
    sampling: ImageSampling,
) -> Result<ImageSource, TestError> {
    let image = ImageHandle::new(Arc::new(decoded)).ok_or(TestError::Missing("image id"))?;
    Ok(ImageSource::Decoded { image, sampling })
}

fn drawn_by_hand(brush: ImageBrush) -> Result<HostTarget, TestError> {
    let extent = PixelExtent::new(SIDE, SIDE)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(|leaf| leaf.draw_image(brush));
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _completed_frame_is_not_needed = ReferenceBackend::new(ReferencePrecision::ExactF64)
        .evaluate_direct_oracle(&mut target, draft.finish_borrowed())?;
    Ok(target)
}

fn assert_opaque_inside(screen: &Screen, drawn: Option<Rect>) {
    for y in 0..SIDE {
        for x in 0..SIDE {
            let center = Point::new(Dp::new(f64::from(x) + 0.5), Dp::new(f64::from(y) + 0.5));
            let inside = drawn.is_some_and(|drawn| drawn.contains(center));
            let alpha = screen.pixel(x, y).alpha();
            assert_eq!(alpha, if inside { 1.0 } else { 0.0 }, "({x}, {y})");
        }
    }
}

#[test]
fn a_png_draws_its_colour_where_it_is_stretched() -> Result<(), EncodedFixtureError> {
    let [red, green, blue] = BLUE;
    let colour = WorkingColor::from_srgb_u8(red, green, blue, 255).to_premultiplied();
    let pixels = WorkingImage::from_pixels(PixelExtent::new(8, 8)?, vec![colour; 64])?;
    let png = encode_png(&pixels, OutputColorSpace::SrgbRgba8)?;
    let image = Image::encoded(png, 8, 8);
    let screen = screen_showing(&image, rect(0.0, 0.0, 72.0, 72.0), ImageFit::Stretch)?;
    assert_near(
        screen.pixel(36, 36),
        premultiplied(Color::rgb(0x0030_6090), 1.0)?,
    );
    Ok(())
}

#[test]
fn cover_draws_the_pixels_of_a_centered_crop_computed_by_hand() -> Result<(), EncodedFixtureError> {
    let pattern = pattern(70, 50)?;
    let destination = rect(3.0, 5.0, 64.0, 64.0);
    let covered = screen_showing(&pattern.image, destination, ImageFit::cover())?;
    let by_hand = drawn_by_hand(ImageBrush {
        image: decoded_source(pattern.decoded, ImageSampling::Linear)?,
        source: PixelRect::from_origin_size(10.0, 0.0, 50.0, 50.0)?,
        destination: PixelRect::from_origin_size(3.0, 5.0, 64.0, 64.0)?,
    })?;
    assert_eq!(covered.pixels(), by_hand.working().pixels());
    Ok(())
}

#[test]
fn an_image_shrunk_on_screen_is_sampled_from_its_mipmaps() -> Result<(), EncodedFixtureError> {
    let pattern = pattern(70, 50)?;
    let shrunk = screen_showing(
        &pattern.image,
        rect(4.0, 4.0, 14.0, 10.0),
        ImageFit::Stretch,
    )?;
    let by_hand = drawn_by_hand(ImageBrush {
        image: decoded_source(pattern.decoded, ImageSampling::Mipmapped)?,
        source: PixelRect::from_origin_size(0.0, 0.0, 70.0, 50.0)?,
        destination: PixelRect::from_origin_size(4.0, 4.0, 14.0, 10.0)?,
    })?;
    assert_eq!(shrunk.pixels(), by_hand.working().pixels());
    Ok(())
}

#[test]
fn contain_leaves_the_rest_of_the_box_empty() -> Result<(), EncodedFixtureError> {
    let pattern = pattern(64, 32)?;
    let contained = screen_showing(
        &pattern.image,
        rect(4.0, 4.0, 64.0, 64.0),
        ImageFit::contain(),
    )?;
    assert_opaque_inside(&contained, Some(rect(4.0, 20.0, 64.0, 32.0)));
    Ok(())
}

#[test]
fn a_frame_draws_only_inside_the_box() -> Result<(), EncodedFixtureError> {
    let pattern = pattern(70, 50)?;
    let destination = rect(16.0, 16.0, 32.0, 32.0);
    let zoomed = ImageFrame::new((-50).pct(), (-50).pct(), 200.pct(), 200.pct());
    let drawn = screen_showing(&pattern.image, destination, ImageFit::Frame(zoomed))?;
    assert_opaque_inside(&drawn, Some(destination));
    let small = ImageFrame::new(8.dp(), 4.dp(), 16.dp(), 12.dp());
    let drawn = screen_showing(&pattern.image, destination, ImageFit::Frame(small))?;
    assert_opaque_inside(&drawn, Some(rect(24.0, 20.0, 16.0, 12.0)));
    Ok(())
}

#[test]
fn a_frame_or_an_image_without_area_draws_nothing() -> Result<(), EncodedFixtureError> {
    let pattern = pattern(70, 50)?;
    let destination = rect(8.0, 8.0, 48.0, 48.0);
    let flat = ImageFrame::new(0.dp(), 0.dp(), 0.dp(), 48.dp());
    let drawn = screen_showing(&pattern.image, destination, ImageFit::Frame(flat))?;
    assert_opaque_inside(&drawn, None);
    let unmeasured = Image::encoded(pattern.png, 0, 0);
    let drawn = screen_showing(&unmeasured, destination, ImageFit::cover())?;
    assert_opaque_inside(&drawn, None);
    Ok(())
}

#[test]
fn an_image_that_declares_another_size_than_its_header_is_left_out()
-> Result<(), EncodedFixtureError> {
    let pattern = pattern(70, 50)?;
    let declared = Image::encoded(pattern.png, 35, 25);
    let screen = screen_showing(&declared, rect(3.0, 5.0, 64.0, 64.0), ImageFit::cover())?;
    assert_eq!(
        screen
            .painter
            .take_draw_failures()
            .count(DrawFailure::ImageSize),
        1
    );
    assert_opaque_inside(&screen, None);
    Ok(())
}

#[test]
fn an_image_cropped_between_pixels_on_a_cached_card_is_the_image_drawn_directly()
-> Result<(), EncodedFixtureError> {
    let pattern = pattern(70, 50)?;
    let fit = ImageFit::Cover(ImagePlacement::at(Anchor::Top).offset(0.vw(), 10.vh()));
    let card = fill(Rect::from_size(side()), Color::rgb(0x0018_2030));
    let scene = tree([
        image_leaf(2, &pattern.image, rect(8.0, 8.0, 48.0, 48.0), fit),
        leaf(1, None, vec![card])?,
    ])?;
    let mut direct = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    direct.paint_all(&scene)?;
    let mut cached = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    let frames: u64 = 3;
    for _ in 0..frames {
        cached.paint_all(&scene)?;
    }
    let stats = cached.painter.render_stats();
    let image_and_card: u64 = 2;
    assert_eq!(stats.cache_misses, image_and_card);
    assert_eq!(stats.cache_hits, image_and_card * (frames - 1));
    assert_eq!(cached.pixels(), direct.pixels());
    Ok(())
}

#[test]
fn a_detached_stream_records_that_it_is_unbound_and_draws_nothing() -> Result<(), TestError> {
    let detached = StreamImage {
        stream: StreamId::default(),
        generation: 1,
        size: TestSurface::new(8, 8).pixel_size(),
    };
    let destination = rect(8.0, 8.0, 48.0, 48.0);
    let stream = StreamLeaf::fitted(detached, destination, ImageFit::cover(), side());
    let mut screen = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    screen.paint_all(&tree([insert(
        1,
        None,
        0,
        Node::Leaf(Content::Stream(stream)),
    )])?)?;
    assert_eq!(
        screen
            .painter
            .take_draw_failures()
            .count(DrawFailure::StreamUnbound),
        1
    );
    assert_opaque_inside(&screen, None);
    Ok(())
}

#[test]
fn a_bound_stream_paints_its_destination_and_is_never_cached() -> Result<(), TestError> {
    let frame = TestSurface::new(8, 8);
    let image = StreamImage {
        stream: StreamId::default(),
        generation: 1,
        size: frame.pixel_size(),
    };
    let extent = PixelExtent::new(frame.pixel_size().width, frame.pixel_size().height)?;
    let [red, green, blue] = BLUE;
    let colour = WorkingColor::from_srgb_u8(red, green, blue, 255).to_premultiplied();
    let texel = [
        f64::from(red) / 255.0,
        f64::from(green) / 255.0,
        f64::from(blue) / 255.0,
        1.0,
    ];
    let sampled = SampledImage::filled(extent, texel);
    let mut screen = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    let premultiplied_srgb = ExternalColor {
        primaries: ColorPrimaries::Srgb,
        alpha: ExternalAlpha::Premultiplied,
        transfer: SampledTransfer::Srgb,
    };
    let bound = screen
        .streams
        .bind(&image, extent.pixel_range(), premultiplied_srgb);
    *screen.target.external_mut() = ExternalPixels::from_iter([(bound, Arc::new(sampled))]);
    let destination = rect(8.0, 8.0, 48.0, 48.0);
    let stream = StreamLeaf::fitted(image, destination, ImageFit::Stretch, side());
    let scene = tree([insert(1, None, 0, Node::Leaf(Content::Stream(stream)))])?;
    let frames: u64 = 3;
    for _ in 0..frames {
        screen.paint_all(&scene)?;
    }
    assert_eq!(screen.painter.take_draw_failures().total(), 0);
    assert_opaque_inside(&screen, Some(destination));
    assert_near(screen.pixel(32, 32), colour);
    let stats = screen.painter.render_stats();
    assert_eq!(stats.cache_hits, 0);
    assert_eq!(stats.cache_misses, 0);
    assert_eq!(stats.uncached_leaves, frames);
    Ok(())
}

#[test]
fn a_bound_stream_inside_a_grafted_namespace_is_collected_and_paints_where_the_graft_is()
-> Result<(), TestError> {
    let frame = TestSurface::new(8, 8);
    let image = StreamImage {
        stream: StreamId::default(),
        generation: 1,
        size: frame.pixel_size(),
    };
    let extent = PixelExtent::new(frame.pixel_size().width, frame.pixel_size().height)?;
    let [red, green, blue] = BLUE;
    let colour = WorkingColor::from_srgb_u8(red, green, blue, 255).to_premultiplied();
    let texel = [
        f64::from(red) / 255.0,
        f64::from(green) / 255.0,
        f64::from(blue) / 255.0,
        1.0,
    ];
    let mut screen = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    let premultiplied_srgb = ExternalColor {
        primaries: ColorPrimaries::Srgb,
        alpha: ExternalAlpha::Premultiplied,
        transfer: SampledTransfer::Srgb,
    };
    let bound = screen
        .streams
        .bind(&image, extent.pixel_range(), premultiplied_srgb);
    let sampled = SampledImage::filled(extent, texel);
    *screen.target.external_mut() = ExternalPixels::from_iter([(bound, Arc::new(sampled))]);
    let mut builder = SceneBuilder::default();
    let namespace = NamespaceIds::default().next_id()?;
    builder.create_namespace(namespace)?;
    let placed = GroupValues {
        transform: Affine::translate(Point::new(Dp::new(16.0), Dp::new(16.0))),
        ..GroupValues::default()
    };
    builder.change(insert(1, None, 0, Node::Group(placed.into())))?;
    builder.change(insert(2, Some(1), 0, Node::Leaf(Content::Graft(namespace))))?;
    builder.end_frame()?;
    let inside = rect(0.0, 0.0, 24.0, 24.0);
    let stream = StreamLeaf::fitted(image.clone(), inside, ImageFit::Stretch, side());
    let mut grafted = builder.grafted(namespace)?;
    grafted.change(insert(1, None, 0, Node::Leaf(Content::Stream(stream))))?;
    grafted.end_frame()?;
    let snapshot = builder.snapshot();
    let presented = snapshot.at(Duration::ZERO);
    let collected: Vec<_> = (presented.paint_order().leaves())
        .filter_map(|leaf| match leaf.content {
            LeafContent::Stream(stream) => Some(stream.image().stream.clone()),
            LeafContent::Packet(_) | LeafContent::Image(_) => None,
        })
        .collect();
    assert_eq!(collected, [image.stream]);
    screen.paint_snapshot(&snapshot, Some(Rect::from_size(side())))?;
    assert_eq!(screen.painter.take_draw_failures().total(), 0);
    assert_opaque_inside(&screen, Some(rect(16.0, 16.0, 24.0, 24.0)));
    assert_near(screen.pixel(28, 28), colour);
    assert_eq!(screen.painter.render_stats().uncached_leaves, 1);
    Ok(())
}

const TRANSLUCENT_SQUARE: [[u8; 4]; 4] = [
    [48, 96, 144, 255],
    [200, 40, 30, 128],
    [20, 90, 220, 1],
    [255, 255, 255, 0],
];

fn working_colour([red, green, blue, alpha]: [u8; 4]) -> WorkingPixel {
    WorkingColor::from_srgb_u8(red, green, blue, alpha).to_premultiplied()
}

fn pixel_image(
    pixels: &[[u8; 4]],
    size: PixelSize,
    format: PixelFormat,
) -> Result<Image, TestError> {
    Ok(Image::from_pixels(pixels.as_flattened(), size, format)?)
}

#[test]
fn translucent_pixels_draw_the_working_colours_of_their_srgb_values() -> Result<(), TestError> {
    let image = pixel_image(
        &TRANSLUCENT_SQUARE,
        TestSurface::new(2, 2).pixel_size(),
        PixelFormat::StraightSrgbRgba8,
    )?;
    let drawn = screen_showing(&image, rect(8.0, 8.0, 48.0, 48.0), ImageFit::Stretch)?;
    let expected = WorkingImage::from_pixels(
        PixelExtent::new(2, 2)?,
        TRANSLUCENT_SQUARE.map(working_colour).to_vec(),
    )?;
    let texels = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let inside_each_texel = [(10, 10), (53, 10), (10, 53), (53, 53)];
    for ((column, row), (x, y)) in texels.into_iter().zip(inside_each_texel) {
        assert_near(drawn.pixel(x, y), expected.pixel(column, row));
    }
    let by_hand = drawn_by_hand(ImageBrush {
        image: decoded_source(expected, ImageSampling::Linear)?,
        source: PixelRect::from_origin_size(0.0, 0.0, 2.0, 2.0)?,
        destination: PixelRect::from_origin_size(8.0, 8.0, 48.0, 48.0)?,
    })?;
    assert_eq!(drawn.pixels(), by_hand.working().pixels());
    Ok(())
}

#[test]
fn pixels_whose_bytes_start_like_a_png_file_draw_as_pixels() -> Result<(), TestError> {
    let signature = [[0x89, b'P', b'N', b'G'], [b'\r', b'\n', 0x1a, b'\n']];
    let image = pixel_image(
        &signature,
        TestSurface::new(2, 1).pixel_size(),
        PixelFormat::StraightSrgbRgba8,
    )?;
    let drawn = screen_showing(&image, rect(0.0, 0.0, 72.0, 36.0), ImageFit::Stretch)?;
    assert_eq!(
        drawn
            .painter
            .take_draw_failures()
            .count(DrawFailure::ImageUndecodable),
        0
    );
    assert_near(drawn.pixel(2, 18), working_colour(signature[0]));
    assert_near(drawn.pixel(69, 18), working_colour(signature[1]));
    Ok(())
}

#[test]
fn premultiplied_pixels_draw_like_the_straight_pixels_they_were_multiplied_from()
-> Result<(), TestError> {
    let third_of_full = 85;
    let size = TestSurface::new(2, 1).pixel_size();
    let shown = |pixels: &[[u8; 4]], format| {
        screen_showing(
            &pixel_image(pixels, size, format)?,
            rect(4.0, 4.0, 64.0, 32.0),
            ImageFit::Stretch,
        )
    };
    let premultiplied = shown(
        &[[10, 20, 85, third_of_full], [0, 0, 0, 0]],
        PixelFormat::PremultipliedSrgbRgba8,
    )?;
    let straight = shown(
        &[[30, 60, 255, third_of_full], [0, 0, 0, 0]],
        PixelFormat::StraightSrgbRgba8,
    )?;
    assert_eq!(premultiplied.pixels(), straight.pixels());
    Ok(())
}

#[test]
fn pixels_wider_than_the_largest_image_are_left_out_as_too_many_pixels() -> Result<(), TestError> {
    let width = u16::try_from(LARGEST_FRAMEBUFFER_PX + 1)?;
    let pixels = vec![[255; 4]; usize::from(width)];
    let image = pixel_image(
        &pixels,
        TestSurface::new(width, 1).pixel_size(),
        PixelFormat::StraightSrgbRgba8,
    )?;
    let screen = screen_showing(&image, rect(8.0, 8.0, 48.0, 48.0), ImageFit::Stretch)?;
    assert_eq!(
        screen
            .painter
            .take_draw_failures()
            .count(DrawFailure::ImagePixels),
        1
    );
    assert_opaque_inside(&screen, None);
    Ok(())
}

#[test]
fn a_pixel_image_keeps_its_decoded_pixels_across_frames_that_draw_it() -> Result<(), TestError> {
    let image = pixel_image(
        &TRANSLUCENT_SQUARE,
        TestSurface::new(2, 2).pixel_size(),
        PixelFormat::StraightSrgbRgba8,
    )?;
    let scene = tree([image_leaf(
        1,
        &image,
        rect(8.0, 8.0, 48.0, 48.0),
        ImageFit::Stretch,
    )])?;
    let mut screen = Screen::new(SIDE, SIDE, Affine::IDENTITY)?;
    let mut decoded_in_each_frame = Vec::<ImageId>::new();
    for _ in 0..3 {
        screen.paint_all(&scene)?;
        let decoded = screen
            .painter
            .images
            .handle_of(&image)
            .map_err(|error| error.failure())?;
        decoded_in_each_frame.push(decoded.id());
    }
    assert!(
        decoded_in_each_frame
            .windows(2)
            .all(|pair| pair[0] == pair[1])
    );
    Ok(())
}
