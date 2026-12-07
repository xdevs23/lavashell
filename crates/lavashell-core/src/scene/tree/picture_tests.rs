// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::{PixelSize, Point, Size};
use crate::image::{Image, ImageFit, ImagePlacement, StreamId, StreamImage};
use crate::units::{Dp, DpExt, VhExt};

const VIEWPORT: Size = Size::new(Dp::new(200.0), Dp::new(100.0));

#[test]
fn an_image_leaf_keeps_its_destination_and_places_its_frame_in_the_viewport() {
    let destination = Rect::new(10.dp(), 20.dp(), 32.dp(), 24.dp());
    let fit = ImageFit::Cover(ImagePlacement::default().offset(0.dp(), 10.vh()));
    let leaf = ImageLeaf::fitted(
        Image::encoded(Vec::new(), 640, 480),
        destination,
        fit,
        VIEWPORT,
    );
    assert_eq!(leaf.destination(), destination);
    assert_eq!(leaf.frame(), Rect::new(0.dp(), 10.dp(), 32.dp(), 24.dp()));
}

#[test]
fn a_stream_leaf_fits_its_frame_to_the_size_of_the_stream() {
    let image = StreamImage {
        stream: StreamId::default(),
        generation: 7,
        size: PixelSize::new(256, 128),
    };
    let destination = Rect::new(10.dp(), 20.dp(), 64.dp(), 64.dp());
    for (fit, frame) in [
        (
            ImageFit::contain(),
            Rect::new(0.dp(), 16.dp(), 64.dp(), 32.dp()),
        ),
        (
            ImageFit::cover(),
            Rect::new((-32).dp(), 0.dp(), 128.dp(), 64.dp()),
        ),
    ] {
        let leaf = StreamLeaf::fitted(image.clone(), destination, fit, VIEWPORT);
        assert_eq!((leaf.destination(), leaf.frame()), (destination, frame));
    }
}

#[test]
fn a_leaf_shows_the_same_picture_as_another_only_with_the_same_image_and_place() {
    let image = Image::encoded(Vec::new(), 64, 64);
    let destination = Rect::new(0.dp(), 0.dp(), 32.dp(), 32.dp());
    let leaf = |image: &Image, destination| {
        ImageLeaf::fitted(image.clone(), destination, ImageFit::Stretch, VIEWPORT)
    };
    let shown = leaf(&image, destination);
    let again = leaf(&image, destination);
    assert_ne!(shown.generation(), again.generation());
    assert!(shown.shows_same(&again));
    assert!(!shown.shows_same(&leaf(&Image::encoded(Vec::new(), 64, 64), destination)));
    assert!(!shown.shows_same(&leaf(
        &image,
        destination.translated(Point::new(1.dp(), 0.dp()))
    )));
}
