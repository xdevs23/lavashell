// SPDX-License-Identifier: GPL-3.0-only
use crate::buffer_importer::HardwareBufferImporter;
use crate::error::Error;
use crate::platform::{ForeignImport, VulkanRenderer};
use crate::surface_stream::SurfaceStream;
use lavashell_core::prelude::{Presented, StreamId};
use lavashell_renderer::{FrameDevice, Latch, LatchedFrames, Painter, Stream, StreamBackend};
use std::collections::HashMap;

pub struct AospStreams {
    frames: LatchedFrames<HardwareBufferImporter>,
    attached: HashMap<StreamId, Stream<SurfaceStream>>,
    supports_presentation_time: bool,
}

impl AospStreams {
    pub(crate) fn new(gpu: &VulkanRenderer) -> Result<Self, Error> {
        Ok(Self {
            frames: LatchedFrames::new(HardwareBufferImporter::new(gpu)?),
            attached: HashMap::new(),
            supports_presentation_time: gpu.supports_presentation_time(),
        })
    }

    #[must_use]
    pub(crate) fn supports_presentation_time(&self) -> bool {
        self.supports_presentation_time
    }

    pub fn attach(&mut self, stream: SurfaceStream) -> StreamId {
        let stream = Stream::new(stream);
        let id = stream.id();
        let _fresh_id_replaces_nothing = self.attached.insert(id.clone(), stream);
        id
    }

    pub fn detach(&mut self, id: &StreamId) -> Option<Stream<SurfaceStream>> {
        (self.attached.remove(id)).inspect(|_| self.frames.detach(id))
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
    type Import = ForeignImport;
    type Error = Error;

    fn draw<T>(
        &mut self,
        gpu: &mut VulkanRenderer,
        painter: &mut Painter,
        tree: Presented<'_>,
        draw: impl FnOnce(FrameDevice<'_, VulkanRenderer, ForeignImport>) -> T,
    ) -> (T, Result<(), Error>) {
        self.frames.draw(gpu, painter, tree, draw)
    }
}

#[cfg(target_os = "android")]
impl lavashell_renderer_vulkan::RendererStreams for AospStreams {
    type Carried = HashMap<StreamId, Stream<SurfaceStream>>;

    fn take_streams(&mut self) -> HashMap<StreamId, Stream<SurfaceStream>> {
        std::mem::take(&mut self.attached)
    }

    fn adopt_streams(&mut self, carried: HashMap<StreamId, Stream<SurfaceStream>>) {
        self.attached.extend(carried);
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
