// SPDX-License-Identifier: GPL-3.0-only

use super::Gpu;
use super::image::{HardwareBuffer, HardwareBufferFormat};
use super::reader::{Event, Log, signalled_fence};
use ash::vk;
use lavashell_core::prelude::PixelSize;
use lavashell_draw::{ColorPrimaries, ExternalAlpha, ExternalColor, PixelExtent, SampledTransfer};
use lavashell_renderer::{CompletionStatus, Sampling, StreamRejection, UnsampledFormat};
use lavashell_renderer_vulkan::Error as RendererError;
use lavashell_test_draw_reference::SampledImage;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::Arc;

pub struct SampledMemory(HardwareBufferMemory);

pub struct HardwareBufferMemory {
    size: PixelSize,
    every_texel_rgba: [u8; 4],
    id: u64,
    format: HardwareBufferFormat,
    fails_import: bool,
    alpha: ExternalAlpha,
    log: Log,
}

impl HardwareBufferMemory {
    pub fn read(
        importer: &ForeignImporter,
        buffer: &HardwareBuffer,
        size: PixelSize,
        alpha: ExternalAlpha,
    ) -> Result<Option<Self>, RendererError> {
        (importer.gpu.reachable()).map_err(RendererError::ImportForeign)?;
        let (buffer, log) = buffer.contents();
        Ok((!buffer.undescribable).then(|| Self {
            size,
            every_texel_rgba: buffer.every_texel_rgba,
            id: buffer.id,
            format: buffer.format,
            fails_import: buffer.fails_import,
            alpha,
            log: log.clone(),
        }))
    }
}

pub struct ForeignImport {
    id: u64,
    texels: Arc<SampledImage>,
    alpha: ExternalAlpha,
    log: Log,
}

impl ForeignImport {
    pub const fn color(&self) -> ExternalColor {
        ExternalColor {
            primaries: ColorPrimaries::Srgb,
            transfer: SampledTransfer::Srgb,
            alpha: self.alpha,
        }
    }

    pub(super) fn acquire(&self) -> Arc<SampledImage> {
        self.log.borrow_mut().push(Event::Acquired(self.id));
        Arc::clone(&self.texels)
    }
}

impl Drop for ForeignImport {
    fn drop(&mut self) {
        self.log.borrow_mut().push(Event::ImportDropped(self.id));
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReleaseError {
    #[error("the simulated GPU did not hand the imports back")]
    HandBack(#[source] RendererError),
    #[error("the host cannot make the release fence of the simulated imports")]
    Fence(#[source] std::io::Error),
}

pub struct Completion(Rc<Gpu>);

impl Completion {
    pub fn status(&self) -> Result<CompletionStatus, RendererError> {
        (self.0.reachable()).map_err(RendererError::CompletionStatus)?;
        Ok(if self.0.busy.get() {
            CompletionStatus::Pending
        } else {
            CompletionStatus::Complete
        })
    }
}

pub struct ForeignImporter {
    gpu: Rc<Gpu>,
}

impl ForeignImporter {
    pub(super) fn new(gpu: &Rc<Gpu>) -> Self {
        Self { gpu: gpu.clone() }
    }
}

impl ForeignImporter {
    pub fn copy_release_fence(&self, fence: &OwnedFd) -> std::io::Result<OwnedFd> {
        if self.gpu.fails_fence_copy.replace(false) {
            return Err(std::io::Error::from(rustix::io::Errno::MFILE));
        }
        fence.try_clone()
    }

    pub fn sampling(&self, memory: HardwareBufferMemory) -> Sampling<SampledMemory> {
        if memory.format == HardwareBufferFormat::R16G16B16A16_FLOAT
            && !self.gpu.sampler_ycbcr_conversion.get()
        {
            let rejection = StreamRejection::BufferFormat(UnsampledFormat::NeedsYcbcrConversion);
            return Sampling::Rejected(rejection);
        }
        Sampling::Sampled(SampledMemory(memory))
    }

    pub fn import(
        &self,
        SampledMemory(memory): &SampledMemory,
    ) -> Result<ForeignImport, RendererError> {
        (self.gpu.reachable()).map_err(RendererError::ImportForeign)?;
        if memory.fails_import {
            let unbindable = lavashell_vulkan::Error::ForeignWithoutMemoryType;
            return Err(RendererError::ImportForeign(unbindable));
        }
        let extent =
            PixelExtent::new(memory.size.width, memory.size.height).map_err(|_empty_buffer| {
                RendererError::ImportForeign(lavashell_vulkan::Error::ImageExtent)
            })?;
        let texel = (memory.every_texel_rgba).map(|code| f64::from(code) / f64::from(u8::MAX));
        let texels = SampledImage::filled(extent, texel);
        let log = memory.log.clone();
        log.borrow_mut().push(Event::Imported(memory.id));
        Ok(ForeignImport {
            id: memory.id,
            texels: Arc::new(texels),
            alpha: memory.alpha,
            log,
        })
    }

    pub fn release(
        &mut self,
        imports: &[Rc<ForeignImport>],
    ) -> Result<Option<OwnedFd>, ReleaseError> {
        (self.gpu.reachable())
            .map_err(|lost| ReleaseError::HandBack(RendererError::SignalRelease(lost)))?;
        for import in imports {
            import.log.borrow_mut().push(Event::HandedBack(import.id));
        }
        if self.gpu.fails_release.replace(false) {
            let refused = lavashell_vulkan::Error::Submit(vk::Result::ERROR_OUT_OF_HOST_MEMORY);
            return Err(ReleaseError::HandBack(RendererError::SignalRelease(
                refused,
            )));
        }
        let fence = signalled_fence().map_err(ReleaseError::Fence)?;
        Ok(Some(fence))
    }

    pub fn completion(&self) -> Result<Completion, RendererError> {
        (self.gpu.reachable()).map_err(RendererError::SubmitCompletion)?;
        if self.gpu.fails_completion.get() {
            let refused = lavashell_vulkan::Error::Submit(vk::Result::ERROR_OUT_OF_HOST_MEMORY);
            return Err(RendererError::SubmitCompletion(refused));
        }
        Ok(Completion(self.gpu.clone()))
    }

    pub fn poll(&mut self) -> Result<(), RendererError> {
        (self.gpu.reachable()).map_err(RendererError::CompletionStatus)
    }
}
