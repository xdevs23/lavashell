// SPDX-License-Identifier: GPL-3.0-only
use crate::buffer_importer::HardwareBufferImporter;
use crate::error::Error;
use crate::platform::VulkanRenderer;
use crate::surface_stream::SurfaceStream;
use lavashell_core::prelude::{Presented, StreamId};
use lavashell_renderer::{FrameDevice, Latch, LatchedFrames, Painter, Stream, StreamBackend};
use std::collections::HashMap;

pub struct AospStreams {
    frames: LatchedFrames<HardwareBufferImporter>,
    attached: HashMap<StreamId, Stream<SurfaceStream>>,
}

impl AospStreams {
    pub(crate) fn new(importer: HardwareBufferImporter) -> Self {
        Self {
            frames: LatchedFrames::new(importer),
            attached: HashMap::new(),
        }
    }

    pub fn attach(&mut self, stream: SurfaceStream) -> StreamId {
        let stream = Stream::new(stream);
        let id = stream.id();
        let _fresh_id_replaces_nothing = self.attached.insert(id.clone(), stream);
        id
    }

    pub fn detach(&mut self, id: &StreamId) -> Result<(), Error> {
        let stream = (self.attached.remove(id)).ok_or_else(|| Error::FindStream(id.clone()))?;
        self.frames.detach(stream)
    }

    pub fn stream(&mut self, id: &StreamId) -> Result<&mut Stream<SurfaceStream>, Error> {
        find(&mut self.attached, id)
    }

    pub fn latch(&mut self, painter: &Painter, id: &StreamId) -> Result<Latch, Error> {
        self.frames.latch(painter, find(&mut self.attached, id)?)
    }

    #[cfg(target_os = "android")]
    #[must_use]
    pub fn foreign_importer(&self) -> &lavashell_renderer_vulkan::ForeignImporter {
        &self.frames.importer().0
    }
}

impl StreamBackend for AospStreams {
    type Gpu = VulkanRenderer;
    type Error = Error;

    fn draw<T>(
        &mut self,
        gpu: &mut VulkanRenderer,
        painter: &mut Painter,
        tree: Presented<'_>,
        draw: impl FnOnce(FrameDevice<'_, VulkanRenderer>) -> T,
    ) -> (T, Result<(), Error>) {
        self.frames.draw(gpu, painter, tree, draw)
    }
}

#[cfg(target_os = "android")]
impl lavashell_renderer_vulkan::RendererStreams for AospStreams {
    fn carry_over(&mut self, lost: &mut Self) {
        self.attached.extend(lost.attached.drain());
    }
}

fn find<'a>(
    attached: &'a mut HashMap<StreamId, Stream<SurfaceStream>>,
    id: &StreamId,
) -> Result<&'a mut Stream<SurfaceStream>, Error> {
    attached
        .get_mut(id)
        .ok_or_else(|| Error::FindStream(id.clone()))
}
