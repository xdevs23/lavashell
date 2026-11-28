// SPDX-License-Identifier: GPL-3.0-only
use crate::{Device, ImageDescription, ImageState, Semaphore};
use ash::vk;
use std::sync::Arc;

pub struct HostImage {
    image: vk::Image,
    device: Arc<Device>,
    description: ImageDescription,
    entry: ImageState,
    exit: ImageState,
    ready: Option<Arc<Semaphore>>,
}

impl HostImage {
    /// # Safety
    /// `image` belongs to `device` and uses exclusive sharing. It has one sample, one mip level and one layer. Its
    /// format, extent and usage are the ones in `description`. It exists until the submissions that use this value
    /// finish.
    /// Earlier host writes are submitted on the device queue. A memory dependency makes them visible to color
    /// attachment reads and writes.
    /// The host resource tracker records the image in `entry`. Later host reads depend on the writes on the device
    /// queue, and they start in `exit`.
    /// When `ready` is given, it has a pending signal on the device queue. Nothing else waits on that signal.
    #[must_use]
    pub unsafe fn new(
        device: &Arc<Device>,
        image: vk::Image,
        description: ImageDescription,
        entry: ImageState,
        exit: ImageState,
        ready: Option<Arc<Semaphore>>,
    ) -> Self {
        Self {
            image,
            device: device.clone(),
            description,
            entry,
            exit,
            ready,
        }
    }

    #[must_use]
    pub fn handle(&self) -> vk::Image {
        self.image
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }

    #[must_use]
    pub fn description(&self) -> ImageDescription {
        self.description
    }

    #[must_use]
    pub fn entry(&self) -> ImageState {
        self.entry
    }

    #[must_use]
    pub fn exit(&self) -> ImageState {
        self.exit
    }

    #[must_use]
    pub fn ready(&self) -> Option<&Arc<Semaphore>> {
        self.ready.as_ref()
    }

    #[must_use]
    pub fn into_ready(self) -> Option<Arc<Semaphore>> {
        self.ready
    }
}
