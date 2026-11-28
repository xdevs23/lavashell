// SPDX-License-Identifier: GPL-3.0-only
use super::super::skia_handoff::{SkiaImage, backend_texture};
use crate::Error;
use ash::vk;
use lavashell_vulkan::{
    Commands, Device, ExternalRelease, HeldImage, ImageState, ImportedImage, QueueFamily,
    Recording, Submitted,
};
use skia_safe::gpu::{self, vk as skvk};
use std::cell::RefCell;
use std::sync::Arc;

pub(super) const ACQUIRED: ImageState =
    ImageState::new(vk::ImageLayout::GENERAL, QueueFamily::Device);

pub(super) struct Allocation {
    pub texture: gpu::BackendTexture,
    image: ImportedImage,
    spare: RefCell<Vec<Commands>>,
}

impl Allocation {
    pub fn import(device: &Arc<Device>, release: &ExternalRelease) -> Result<Self, Error> {
        let description = release.description();
        if description.format != vk::Format::R8G8B8A8_SRGB {
            return Err(Error::SceneFormat(description.format));
        }
        let extent = description.extent;
        let (Ok(width), Ok(height)) = (i32::try_from(extent.width), i32::try_from(extent.height))
        else {
            return Err(Error::SceneSize(extent));
        };
        let image = ImportedImage::new(device, release).map_err(Error::ImportScene)?;
        let skia = SkiaImage {
            image: image.image().handle(),
            layout: skvk::ImageLayout::GENERAL,
            format: skvk::Format::R8G8B8A8_SRGB,
            usage: description.usage,
            queue_family: device.queue_family(),
            conversion: None,
        };
        // SAFETY: Skia receives the image handle without a lifetime. The allocation has a reference to the image.
        // Skia reads the image only while a lease has a reference to the allocation. An allocation is dropped only
        // after the GPU work submitted before the drop is complete and after its texture is purged from the Skia
        // cache.
        let texture = unsafe { backend_texture(&skia, (width, height), "external scene") }?;
        Ok(Self {
            texture,
            image,
            spare: RefCell::new(Vec::new()),
        })
    }

    pub fn acquire(&self, release: ExternalRelease) -> Result<(Submitted, HeldImage), Error> {
        let mut recording = self.recording().map_err(Error::AcquireScene)?;
        let held = (recording.acquire(&self.image, release)).map_err(Error::AcquireScene)?;
        let submitted = (recording.transition(held.image(), ACQUIRED))
            .and_then(|()| recording.finish()?.submit())
            .map_err(Error::AcquireScene)?;
        Ok((submitted, held))
    }

    pub fn recording(&self) -> Result<Recording, lavashell_vulkan::Error> {
        let spare = self.spare.borrow_mut().pop();
        spare
            .map_or_else(|| Commands::new(self.image.image().device()), Ok)
            .and_then(Commands::record)
    }

    pub fn returned(&self, commands: impl IntoIterator<Item = Commands>) {
        self.spare.borrow_mut().extend(commands);
    }
}
