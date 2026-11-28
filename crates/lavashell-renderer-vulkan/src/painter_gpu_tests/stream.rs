// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanRenderer;
use crate::test_error::TestError;
use crate::vulkan::OffscreenSurface;
use lavashell_core::prelude::*;
use lavashell_renderer::test_surfaces::{TestSurface, pixels};
use lavashell_renderer::{DrawFailure, Fonts, Painter, StreamFrames};
use skia_safe::{Color as SkColor, IPoint, Surface};

const SURFACE: TestSurface = TestSurface::new(32, 32);

fn filled(gpu: &mut VulkanRenderer, color: SkColor) -> Result<OffscreenSurface, TestError> {
    let mut surface = gpu.offscreen(SURFACE.pixel_size())?;
    let _canvas_returned_for_chaining = surface.canvas().clear(color);
    Ok(surface)
}

fn paint(
    gpu: &mut VulkanRenderer,
    painter: &mut Painter,
    streams: &StreamFrames,
    image: StreamImage,
) -> Result<OffscreenSurface, TestError> {
    let mut target = filled(gpu, SkColor::TRANSPARENT)?;
    let whole = SURFACE.bounds();
    let commands = [DrawCommand::StreamImage {
        image,
        destination: whole,
        frame: whole,
    }];
    painter.paint_streams_as_leaf(target.canvas(), &commands, Density::ONE, streams)?;
    Ok(target)
}

fn middle(target: &mut Surface) -> Result<[u8; 4], TestError> {
    let column = u16::try_from(SURFACE.middle_column())?;
    let row = u16::try_from(SURFACE.middle_row())?;
    Ok(pixels(target).at(column, row))
}

#[test]
fn a_rebind_or_retire_after_a_paint_leaves_the_reads_queued_by_that_paint_intact()
-> Result<(), TestError> {
    let mut gpu = VulkanRenderer::headless()?;
    let mut painter = gpu.painter(&Fonts::new(lavashell_renderer::SystemFonts::default()))?;
    let mut streams = StreamFrames::default();
    let stream = StreamId::default();
    let image = |generation| StreamImage {
        stream: stream.clone(),
        generation,
        size: SURFACE.pixel_size(),
    };
    let mut red = filled(&mut gpu, SkColor::RED)?;
    streams.bind(&image(1), red.image_snapshot().into(), IPoint::new(0, 0));
    let mut first = paint(&mut gpu, &mut painter, &streams, image(1))?;
    let mut blue = filled(&mut gpu, SkColor::BLUE)?;
    streams.bind(&image(2), blue.image_snapshot().into(), IPoint::new(0, 0));
    drop(red);
    assert_eq!(middle(&mut first)?, [255, 0, 0, 255]);
    let mut second = paint(&mut gpu, &mut painter, &streams, image(2))?;
    streams.retire(&stream);
    drop(blue);
    assert_eq!(middle(&mut second)?, [0, 0, 255, 255]);
    let mut retired = paint(&mut gpu, &mut painter, &streams, image(2))?;
    assert_eq!(middle(&mut retired)?, [0, 0, 0, 0]);
    assert_eq!(painter.recorded_failures(DrawFailure::StreamUnbound), 1);
    painter.retire_gpu_resources();
    Ok(())
}
