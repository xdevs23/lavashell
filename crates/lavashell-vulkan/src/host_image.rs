// SPDX-License-Identifier: GPL-3.0-only
use crate::ownership::KeepAlive;
use crate::render_target_claim::RenderTargetClaim;
use crate::{
    Device, Image, ImageDescription, ImageFormat, ImageState, QueueFamily, SignaledSemaphore,
};
use ash::vk;
use std::sync::Arc;

pub struct HostOwnedImage {
    image: Arc<Image>,
    description: ImageDescription,
}

pub struct HostImage {
    pub(crate) image: RenderTargetClaim,
    pub(crate) entry: ImageState,
    pub(crate) exit: ImageState,
    pub(crate) ready: SignaledSemaphore,
}

impl HostOwnedImage {
    /// # Safety
    /// `image` belongs to `device` and uses exclusive sharing. It has one sample, one mip level and one layer. Its
    /// format, extent and usage are the ones in `description`. It exists while `keep_alive` exists.
    #[must_use]
    pub unsafe fn new(
        device: &Arc<Device>,
        image: vk::Image,
        description: ImageDescription,
        keep_alive: KeepAlive,
    ) -> Self {
        Self {
            image: Arc::new(Image::of_host(device, image, &description, keep_alive)),
            description,
        }
    }

    #[must_use]
    pub fn handle(&self) -> vk::Image {
        self.image.handle()
    }

    #[must_use]
    pub fn description(&self) -> ImageDescription {
        self.description
    }
}

impl HostImage {
    /// # Safety
    /// Earlier host writes to `image` are submitted on the queue of its device before the signal of `ready`, and a
    /// memory dependency makes them visible to every later command on that queue. The host resource tracker records
    /// the image in `entry`. Later host uses of the image start in `exit` and depend on the writes on the device queue.
    #[must_use]
    pub unsafe fn new(
        image: &HostOwnedImage,
        entry: ImageState,
        exit: ImageState,
        ready: SignaledSemaphore,
    ) -> Self {
        Self {
            image: RenderTargetClaim::new(&image.image),
            entry,
            exit,
            ready,
        }
    }

    #[must_use]
    pub fn discarding(image: &Arc<Image>, exit: ImageState, ready: SignaledSemaphore) -> Self {
        Self {
            image: RenderTargetClaim::new(image),
            entry: ImageState::new(vk::ImageLayout::UNDEFINED, QueueFamily::Device),
            exit,
            ready,
        }
    }

    #[must_use]
    pub fn format(&self) -> ImageFormat {
        self.image.format()
    }

    pub fn extent(&self) -> vk::Extent2D {
        self.image.extent()
    }
}
