// SPDX-License-Identifier: GPL-3.0-only
use crate::buffer_importer::HardwareBufferImporter;
use crate::error::Error;
use crate::native_api::ForeignImports;
use crate::surface_stream::SurfaceStream;
use lavashell_core::prelude::{Presented, StreamId};
use lavashell_renderer::{FrameDevice, Latch, LatchedFrames, Painter, Stream, StreamBackend};
use lavashell_renderer_vulkan::{ForeignImport, RendererStreams, VulkanRenderer};
use std::collections::HashMap;

type AttachedStreams<P> = HashMap<StreamId, Stream<SurfaceStream<P>>>;

pub struct AospStreams<P: ForeignImports> {
    frames: LatchedFrames<HardwareBufferImporter<P>>,
    attached: AttachedStreams<P>,
    supports_presentation_time: bool,
}

impl<P: ForeignImports> AospStreams<P> {
    pub(crate) fn new(gpu: &P::Gpu) -> Result<Self, Error<P>> {
        Ok(Self {
            frames: LatchedFrames::new(HardwareBufferImporter::new(gpu)?),
            attached: HashMap::new(),
            supports_presentation_time: P::supports_presentation_time(gpu),
        })
    }

    #[must_use]
    pub(crate) fn supports_presentation_time(&self) -> bool {
        self.supports_presentation_time
    }

    pub fn attach(&mut self, stream: SurfaceStream<P>) -> StreamId {
        let stream = Stream::new(stream);
        let id = stream.id();
        let _fresh_id_replaces_nothing = self.attached.insert(id.clone(), stream);
        id
    }

    pub fn detach(&mut self, id: &StreamId) -> Option<Stream<SurfaceStream<P>>> {
        (self.attached.remove(id)).inspect(|_| self.frames.detach(id))
    }

    pub fn stream(&mut self, id: &StreamId) -> Result<&mut Stream<SurfaceStream<P>>, Error<P>> {
        find(&mut self.attached, id)
    }

    pub fn latch(&mut self, painter: &Painter, id: &StreamId) -> Result<Latch, Error<P>> {
        self.frames.latch(painter, find(&mut self.attached, id)?)
    }

    #[must_use]
    pub fn foreign_importer(&self) -> &P::Importer {
        &self.frames.importer().0
    }
}

impl<P: ForeignImports> StreamBackend for AospStreams<P> {
    type Gpu = P::Gpu;
    type Import = P::Import;
    type Error = Error<P>;

    fn draw<T>(
        &mut self,
        gpu: &mut P::Gpu,
        painter: &mut Painter,
        tree: Presented<'_>,
        draw: impl FnOnce(FrameDevice<'_, P::Gpu, P::Import>) -> T,
    ) -> (T, Result<(), Error<P>>) {
        self.frames.draw(gpu, painter, tree, draw)
    }
}

impl<P: ForeignImports<Gpu = VulkanRenderer, Import = ForeignImport>> RendererStreams
    for AospStreams<P>
{
    type Carried = AttachedStreams<P>;

    fn take_streams(&mut self) -> AttachedStreams<P> {
        std::mem::take(&mut self.attached)
    }

    fn adopt_streams(&mut self, carried: AttachedStreams<P>) {
        self.attached.extend(carried);
    }
}

fn find<'a, P: ForeignImports>(
    attached: &'a mut AttachedStreams<P>,
    id: &StreamId,
) -> Result<&'a mut Stream<SurfaceStream<P>>, Error<P>> {
    attached
        .get_mut(id)
        .ok_or_else(|| Error::FindStream(id.clone()))
}
