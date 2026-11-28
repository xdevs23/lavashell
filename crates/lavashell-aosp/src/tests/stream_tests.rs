// SPDX-License-Identifier: GPL-3.0-only
mod failures;
mod latch;
mod surfaces;

use super::warnings;
use crate::buffer_importer::HardwareBufferImporter;
use crate::platform::{
    Buffer, Gpu, Producer, SIDE, SURFACE_SIZE, Simulation, TestError, VulkanRenderer,
};
use crate::streams::AospStreams;
use crate::surface_stream::{StreamFormat, SurfaceStream};
use crate::{BufferSizes, BufferSizesError, Error};
use lavashell_core::prelude::*;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::FrameOutcome;
use lavashell_renderer::{
    Fonts, FrameDevice, Latch, Painter, Stream, StreamBackend, SurfaceFrame, skia,
};
use std::sync::Arc;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

const MIDDLE: i32 = SIDE / 2;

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
        let gpu = VulkanRenderer::new()?;
        let painter = gpu.painter(&Fonts::new(lavashell_renderer::SystemFonts::default()))?;
        let streams = HardwareBufferImporter::new(&gpu).map(AospStreams::new)?;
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
        producer.queue(Buffer::new(1, SURFACE_SIZE, skia::Color::RED));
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
        let shown = snapshot.at(FrameTime::default().presentation);
        let draw_frame =
            |device: FrameDevice<'_, VulkanRenderer>| -> Result<FrameOutcome, TestError> {
                let FrameDevice {
                    gpu,
                    painter,
                    streams,
                } = device;
                let mut painted = Ok(());
                let outcome = gpu.present(|canvas| {
                    let whole = SurfaceFrame {
                        surface: SurfaceId::numbered(1),
                        tree: shown,
                        dp_to_output: Affine::IDENTITY,
                        damage: Some(Rect::new(0.dp(), 0.dp(), SIDE.dp(), SIDE.dp())),
                        clear: skia::Color::TRANSPARENT,
                        scene: None,
                        shape: None,
                        streams,
                    };
                    painted = painter.paint_surface(canvas, whole);
                })?;
                painted?;
                Ok(outcome)
            };
        (self.streams).draw(&mut self.gpu, &mut self.painter, shown, draw_frame)
    }

    fn render(&mut self, image: &StreamImage) -> Result<FrameOutcome, TestError> {
        let (frame, streams) = self.draw(&SceneTree::with_leaf(whole_surface(image.clone()))?);
        let outcome = frame?;
        streams?;
        Ok(outcome)
    }

    fn pixel(&self, x: i32, y: i32) -> Result<[u8; 4], TestError> {
        self.gpu.pixel(x, y)
    }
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
