// SPDX-License-Identifier: GPL-3.0-only
use crate::fd::exported_fd;
use crate::image_memory::Allocation;
use crate::ownership::KeepAlive;
use crate::{
    Device, DeviceIdentity, Error, Image, ImageDescription, RecordableImage, RecordedImage,
};
use ash::vk;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Weak};

pub struct ExportableImage {
    image: Arc<Image>,
    description: ImageDescription,
    memory: vk::DeviceMemory,
    allocation: Allocation,
}

impl ExportableImage {
    pub(crate) fn new(
        image: Image,
        description: ImageDescription,
        memory: vk::DeviceMemory,
        allocation: Allocation,
    ) -> Self {
        Self {
            image: Arc::new(image),
            description,
            memory,
            allocation,
        }
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        self.image.device()
    }

    #[must_use]
    pub fn handle(&self) -> vk::Image {
        self.image.handle()
    }

    #[must_use]
    pub fn keep_alive(&self) -> KeepAlive {
        self.image.clone()
    }

    pub(crate) fn exported_from(&self) -> Weak<Image> {
        Arc::downgrade(&self.image)
    }

    #[must_use]
    pub fn description(&self) -> ImageDescription {
        self.description
    }

    pub fn export(&self) -> Result<OpaqueFdExport, Error> {
        let device = self.image.device();
        let functions =
            ash::khr::external_memory_fd::Device::new(device.instance().ash(), device.ash());
        let info = vk::MemoryGetFdInfoKHR::default()
            .memory(self.memory)
            .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
        // SAFETY: ash 0.38 offers vkGetMemoryFdKHR only as an unsafe function. The device enables the extension, which
        // `Image::exportable` required, and the memory is live and was allocated exportable as an opaque fd.
        let raw = unsafe { functions.get_memory_fd(&info) }.map_err(Error::ExportMemory)?;
        // SAFETY: `raw` comes from the export above, and an opaque fd export hands its descriptor to the caller alone.
        let fd = unsafe { exported_fd(raw) }.ok_or(Error::MemoryWithoutDescriptor)?;
        Ok(OpaqueFdExport::new(
            fd,
            self.description,
            self.allocation,
            device.physical_device().identity()?,
        ))
    }
}

impl RecordableImage for ExportableImage {
    fn recorded_image(&self) -> RecordedImage<'_> {
        RecordedImage::of(&self.image)
    }
}

pub struct OpaqueFdExport {
    fd: OwnedFd,
    description: ImageDescription,
    allocation: Allocation,
    exporter: DeviceIdentity,
}

impl OpaqueFdExport {
    pub(crate) fn new(
        fd: OwnedFd,
        description: ImageDescription,
        allocation: Allocation,
        exporter: DeviceIdentity,
    ) -> Self {
        Self {
            fd,
            description,
            allocation,
            exporter,
        }
    }

    pub fn try_clone(&self) -> Result<Self, Error> {
        Ok(Self {
            fd: self.fd.try_clone().map_err(Error::DuplicateDescriptor)?,
            ..*self
        })
    }

    pub(crate) fn fd(&self) -> &OwnedFd {
        &self.fd
    }

    #[must_use]
    pub fn description(&self) -> ImageDescription {
        self.description
    }

    pub(crate) fn allocation(&self) -> Allocation {
        self.allocation
    }

    pub(crate) fn exporter(&self) -> DeviceIdentity {
        self.exporter
    }
}
