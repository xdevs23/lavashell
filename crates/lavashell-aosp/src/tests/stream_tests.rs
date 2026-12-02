// SPDX-License-Identifier: GPL-3.0-only
mod failures;
mod latch;
mod surfaces;

use super::registered::registered_store;
use super::warnings;
use crate::platform::{
    Buffer, ForeignImport, Gpu, Producer, SIDE, SURFACE_SIZE, Simulation, TestError, VulkanRenderer,
};
use crate::streams::AospStreams;
use crate::surface_stream::{StreamFormat, SurfaceStream};
use crate::{BufferSizes, BufferSizesError, Error};
use lavashell_core::prelude::*;
use lavashell_core::surface::SurfaceId;
use lavashell_draw::GlyphPositioning;
use lavashell_platform::{FrameOutcome, StreamTask};
use lavashell_renderer::text::{
    DestinationOpacity, PixelGeometry, TextAntialiasing, TextConfiguration, TextDestination,
    TextRendering,
};
use lavashell_renderer::{
    FrameDevice, FrameRequest, Latch, Painter, Stream, StreamBackend, SystemFonts,
    create_unregistered_fonts,
};
use std::sync::Arc;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const TRANSPARENT: [u8; 4] = [0; 4];

const MIDDLE: i32 = SIDE / 2;

const GRAYSCALE_TEXT: TextConfiguration = TextConfiguration {
    rendering: TextRendering {
        positioning: GlyphPositioning::QuarterPixel,
        antialiasing: TextAntialiasing::Grayscale,
    },
    destination: TextDestination {
        opacity: DestinationOpacity::MaybeTranslucent,
        geometry: PixelGeometry::None,
    },
};

fn surface_sizes() -> Result<BufferSizes, BufferSizesError> {
    BufferSizes::new(SURFACE_SIZE, SURFACE_SIZE)
}

struct ShownStream {
    stream: StreamId,
    producer: Producer,
    image: StreamImage,
}

struct Display {
    gpu: VulkanRenderer,
    painter: Painter,
    streams: AospStreams,
    simulation: Simulation,
}

impl Display {
    fn new() -> Result<Self, TestError> {
        Self::on(Simulation::start())
    }

    fn on(simulation: Simulation) -> Result<Self, TestError> {
        let registered = registered_store();
        let gpu = VulkanRenderer::new(&registered)?;
        let fonts = create_unregistered_fonts(SystemFonts::registered_in(&registered));
        let painter = Painter::new(&registered, &fonts, GRAYSCALE_TEXT)?;
        let streams = AospStreams::new(&gpu)?;
        Ok(Self {
            gpu,
            painter,
            streams,
            simulation,
        })
    }

    fn device(&self) -> &Gpu {
        &self.simulation.gpu
    }

    fn create_stream(
        &mut self,
        sizes: BufferSizes,
        format: StreamFormat,
    ) -> Result<StreamId, Error> {
        SurfaceStream::new(sizes, format).map(|stream| self.streams.attach(stream))
    }

    fn stream(&mut self, id: &StreamId) -> Result<&mut Stream<SurfaceStream>, Error> {
        self.streams.stream(id)
    }

    fn source(&mut self, id: &StreamId) -> Result<&mut SurfaceStream, Error> {
        self.stream(id).map(Stream::source_mut)
    }

    fn producer(&mut self, id: &StreamId) -> Result<Producer, TestError> {
        producer(self.source(id)?)
    }

    fn latch(&mut self, id: &StreamId) -> Result<Latch, Error> {
        self.streams.latch(&self.painter, id)
    }

    fn latched(&mut self, id: &StreamId) -> Result<StreamImage, TestError> {
        match self.latch(id)? {
            Latch::Frame(image) => Ok(image),
            other => Err(TestError::NoNewFrame(other)),
        }
    }

    fn show_red_frame(&mut self) -> Result<ShownStream, TestError> {
        let stream = self.create_stream(surface_sizes()?, StreamFormat::Rgba8888)?;
        let producer = self.producer(&stream)?;
        producer.queue(Buffer::new(1, SURFACE_SIZE, RED));
        let image = self.latched(&stream)?;
        assert_eq!(self.render(&image)?, FrameOutcome::Shown);
        producer.clear_events();
        Ok(ShownStream {
            stream,
            producer,
            image,
        })
    }

    fn draw(&mut self, tree: &SceneTree) -> (Result<FrameOutcome, TestError>, Result<(), Error>) {
        let snapshot = tree.snapshot();
        let time = FrameTime::default();
        let whole = Size::new(SIDE.dp(), SIDE.dp());
        let draw_frame = |device: FrameDevice<'_, VulkanRenderer, ForeignImport>| {
            let FrameDevice {
                gpu,
                painter,
                streams,
                imports,
            } = device;
            let request = FrameRequest {
                surface: SurfaceId::numbered(1),
                scaled_viewport: ScaledViewport {
                    viewport: Viewport::new(whole, Density::ONE),
                    scale: PixelScale::SQUARE,
                },
                time,
                snapshot: &snapshot,
                scene: None,
                streams,
            };
            gpu.present(painter, request, &imports)
        };
        let shown = snapshot.at(time.presentation);
        (self.streams).draw(&mut self.gpu, &mut self.painter, shown, draw_frame)
    }

    fn render(&mut self, image: &StreamImage) -> Result<FrameOutcome, TestError> {
        let (frame, streams) = self.draw(&SceneTree::with_leaf(whole_surface(image.clone()))?);
        let outcome = frame?;
        streams?;
        Ok(outcome)
    }

    fn pixel(&self, x: i32, y: i32) -> Result<[u8; 4], TestError> {
        self.gpu.pixel(u32::try_from(x)?, u32::try_from(y)?)
    }
}

pub(super) fn run_stream_tasks(
    display_timing: bool,
    tasks: impl IntoIterator<Item = StreamTask<AospStreams>>,
) -> Result<(), TestError> {
    let mut display = display_with_display_timing(display_timing)?;
    for task in tasks {
        task(&mut display.streams, &display.painter);
    }
    Ok(())
}

fn display_with_display_timing(display_timing: bool) -> Result<Display, TestError> {
    let simulation = Simulation::start();
    simulation.gpu.display_timing.set(display_timing);
    Display::on(simulation)
}

fn producer(stream: &SurfaceStream) -> Result<Producer, TestError> {
    Producer::of(stream.native_window())
}

fn whole_surface(image: StreamImage) -> [DrawCommand; 1] {
    let whole = Rect::new(0.dp(), 0.dp(), SIDE.dp(), SIDE.dp());
    [DrawCommand::StreamImage {
        image,
        destination: whole,
        frame: whole,
    }]
}

#[test]
fn the_streams_tell_whether_their_device_presents_at_frame_times() -> Result<(), TestError> {
    let timed = display_with_display_timing(true)?;
    let untimed = display_with_display_timing(false)?;
    assert!(timed.streams.supports_presentation_time());
    assert!(!untimed.streams.supports_presentation_time());
    Ok(())
}
