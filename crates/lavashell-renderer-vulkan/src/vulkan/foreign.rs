// SPDX-License-Identifier: GPL-3.0-only

use super::buffer_format::{ImportFormat, import_format};
use super::completion::finish_completed;
use super::deferred_release::{DeferredRelease, ReleaseQueue};
use super::skia_handoff::{SkiaImage, backend_texture, set_texture_states};
use super::{Completion, VulkanRenderer};
use crate::Error;
use ash::ext::queue_family_foreign;
use ash::khr::external_semaphore_fd;
use ash::vk;
use lavashell_core::prelude::PixelSize;
use lavashell_renderer::{Sampling, StreamImportHandle, StreamPixels, StreamRejection};
use lavashell_vulkan::{
    Device, DeviceFeature, ExtensionSet, ForeignMemory, Image, ImportableForeign,
};
use skia_safe::gpu::{self, SurfaceOrigin, vk as skvk};
use skia_safe::{AlphaType, ColorSpace, ColorType};
use std::ffi::CStr;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::Arc;

pub const FOREIGN_IMPORT_EXTENSIONS: [&CStr; 2] =
    [external_semaphore_fd::NAME, queue_family_foreign::NAME];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignAlpha {
    Premultiplied,
    Undefined,
}

pub trait ForeignBuffer: ForeignMemory {
    fn alpha(&self) -> ForeignAlpha;
}

pub struct SampledMemory<M> {
    memory: M,
    alpha: ForeignAlpha,
    format: ImportFormat,
    importable: ImportableForeign,
}

pub struct ForeignImport {
    texture: gpu::BackendTexture,
    alpha: ForeignAlpha,
    image: Option<Arc<Image>>,
    retired: DeferredRelease<Arc<Image>>,
}

impl StreamImportHandle for ForeignImport {}

impl Drop for ForeignImport {
    fn drop(&mut self) {
        if let Some(image) = self.image.take()
            && let Err(unpolled) = self.retired.defer(image)
        {
            drop_after_idle(vec![unpolled]);
        }
    }
}

fn drop_after_idle(images: Vec<Arc<Image>>) {
    if let Some(image) = images.first()
        && let Err(error) = image.device().wait_idle()
    {
        log::error!("foreign imports are dropped without finishing their GPU work: {error}");
    }
    drop(images);
}

struct InFlight {
    completion: Completion,
    images: Vec<Arc<Image>>,
}

impl InFlight {
    fn finish(self) {
        drop(self.images);
    }
}

pub struct ForeignImporter {
    device: Arc<Device>,
    in_flight: Vec<InFlight>,
    retired: ReleaseQueue<Arc<Image>>,
}

impl Drop for ForeignImporter {
    fn drop(&mut self) {
        drop_after_idle(self.retired.take_deferred());
    }
}

impl VulkanRenderer {
    fn wrap_foreign_texture(&mut self, import: &ForeignImport) -> Option<skia_safe::Image> {
        let (color, alpha) = match import.alpha {
            ForeignAlpha::Premultiplied => (ColorType::RGBA8888, AlphaType::Premul),
            ForeignAlpha::Undefined => (ColorType::RGB888x, AlphaType::Opaque),
        };
        gpu::images::borrow_texture_from(
            &mut self.context,
            &import.texture,
            SurfaceOrigin::TopLeft,
            color,
            alpha,
            ColorSpace::new_srgb(),
        )
    }

    fn release_foreign_textures<'a>(
        &mut self,
        imports: impl IntoIterator<Item = &'a ForeignImport>,
    ) -> Result<(), Error> {
        let foreign = skvk::mutable_texture_states::new_vulkan(
            skvk::ImageLayout::UNDEFINED,
            vk::QUEUE_FAMILY_FOREIGN_EXT,
        );
        let textures = imports.into_iter().map(|import| &import.texture);
        set_texture_states(
            &mut self.context,
            textures,
            &foreign,
            Error::HandBackForeign,
        )
    }

    pub fn foreign_importer<M: ForeignMemory>(&self) -> Result<ForeignImporter, Error> {
        let device = self.context.device();
        (device.require(&FOREIGN_IMPORT_EXTENSIONS))
            .and_then(|()| device.require(M::EXTENSIONS))
            .map_err(Error::ForeignExtensions)?;
        Ok(ForeignImporter {
            device: device.clone(),
            in_flight: Vec::new(),
            retired: ReleaseQueue::default(),
        })
    }
}

impl ForeignImporter {
    #[must_use]
    pub fn device(&self) -> &Device {
        &self.device
    }

    #[must_use]
    pub fn sampling<M: ForeignBuffer>(&self, memory: M) -> Sampling<SampledMemory<M>> {
        let foreign = &memory.description().format;
        let ycbcr_conversion =
            (self.device.features()).contains(DeviceFeature::SamplerYcbcrConversion);
        let format = match import_format(foreign, ycbcr_conversion) {
            Ok(format) => format,
            Err(rejection) => return Sampling::Rejected(rejection),
        };
        let Ok(importable) = memory.description().importable(format.sampling()) else {
            return Sampling::Rejected(StreamRejection::UnusableBuffer);
        };
        let alpha = if foreign.components.a == vk::ComponentSwizzle::ONE {
            ForeignAlpha::Undefined
        } else {
            memory.alpha()
        };
        Sampling::Sampled(SampledMemory {
            memory,
            alpha,
            format,
            importable,
        })
    }

    pub fn import<M: ForeignMemory>(
        &self,
        sampled: &SampledMemory<M>,
    ) -> Result<ForeignImport, Error> {
        let description = sampled.memory.description();
        let size = PixelSize::new(description.extent.width, description.extent.height);
        let (width, height) = size.signed().ok_or(Error::ForeignSize(size))?;
        let format = sampled.format;
        let image = Image::import_foreign(
            &self.device,
            &sampled.memory,
            &sampled.importable,
            format.usage(),
        )
        .map_err(Error::ImportForeign)?;
        let skia = SkiaImage {
            image: image.handle(),
            layout: skvk::ImageLayout::UNDEFINED,
            format: format.skia_format(),
            usage: format.usage(),
            queue_family: vk::QUEUE_FAMILY_FOREIGN_EXT,
            conversion: format.conversion(),
        };
        // SAFETY: Skia receives the image without a lifetime. The import has a reference to the image, and every Skia
        // image made from the import by `acquire` has a reference to the import. Once the import is dropped, the
        // image moves to `retired`. The image is destroyed after the GPU has finished the work submitted before the
        // next poll, or after the device is idle when nothing polls anymore.
        let texture = unsafe { backend_texture(&skia, (width, height), "foreign memory") }?;
        Ok(ForeignImport {
            texture,
            alpha: sampled.alpha,
            image: Some(image),
            retired: self.retired.create_handle(),
        })
    }

    pub fn acquire(
        &self,
        gpu: &mut VulkanRenderer,
        import: &Rc<ForeignImport>,
    ) -> Result<StreamPixels, Error> {
        let image = gpu.wrap_foreign_texture(import).ok_or(Error::WrapForeign)?;
        Ok(StreamPixels::imported(image, import.clone()))
    }

    pub fn release<'a>(
        &mut self,
        gpu: &mut VulkanRenderer,
        imports: impl IntoIterator<Item = &'a ForeignImport>,
    ) -> Result<Option<OwnedFd>, Error> {
        gpu.release_foreign_textures(imports)?;
        let signal = (self.device.signal_sync_fd()).map_err(Error::SignalRelease)?;
        self.in_flight.push(InFlight {
            completion: Completion::of_submission(signal.submission),
            images: self.retired.take_deferred(),
        });
        Ok(signal.fence)
    }

    pub fn completion(&self) -> Result<Completion, Error> {
        Completion::after_submitted(&self.device)
    }

    pub fn poll(&mut self) -> Result<(), Error> {
        finish_completed(
            &mut self.in_flight,
            |in_flight| &in_flight.completion,
            InFlight::finish,
        )?;
        let retired = self.retired.take_deferred();
        if !retired.is_empty() {
            let completion = Completion::after_submitted(&self.device)?;
            self.in_flight.push(InFlight {
                completion,
                images: retired,
            });
        }
        Ok(())
    }
}
