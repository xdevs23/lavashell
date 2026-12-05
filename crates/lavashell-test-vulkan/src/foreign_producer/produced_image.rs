// SPDX-License-Identifier: GPL-3.0-only
use super::exportable_image::{ExportableImageDescription, HANDLE_TYPE};
use super::{ForeignProducerError, ProducerDevice, ProducerStep, failed_at};
use crate::memory_type::device_local_memory_type;
use ash::vk;
use lavashell_vulkan::Device;
use std::os::fd::{FromRawFd, OwnedFd};

pub(super) struct ProducedImage<'d> {
    device: &'d ProducerDevice,
    image: vk::Image,
    memory: vk::DeviceMemory,
    allocation_size: vk::DeviceSize,
    memory_type: u32,
}

impl<'d> ProducedImage<'d> {
    pub(super) fn new(
        consumer: &Device,
        device: &'d ProducerDevice,
        exportable: &ExportableImageDescription,
    ) -> Result<Self, ForeignProducerError> {
        let raw = device.raw();
        let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(HANDLE_TYPE);
        let info = exportable.create_info().push_next(&mut external);
        // SAFETY: ash 0.38 offers vkCreateImage only as an unsafe function. The create info describes a single-sampled
        // 2D image with one level and one layer, in optimal tiling, whose memory may be exported as an opaque fd,
        // which the producer device enabled. `ExportableImageDescription::queried` found its extent nonzero and within
        // the largest extent the physical device of the producer device supports for its format, tiling, usage and
        // handle type, and that physical device can export memory of such an image. The info with its chain exists
        // through the call.
        let image = unsafe { raw.create_image(&info, None) }
            .map_err(failed_at(ProducerStep::CreateImage))?;
        let mut produced = Self {
            device,
            image,
            memory: vk::DeviceMemory::null(),
            allocation_size: 0,
            memory_type: 0,
        };
        // SAFETY: ash 0.38 offers vkGetImageMemoryRequirements only as an unsafe function. The image was created on
        // this device just above.
        let requirements = unsafe { raw.get_image_memory_requirements(image) };
        let memory_type = device_local_memory_type(consumer, requirements.memory_type_bits).ok_or(
            ForeignProducerError::NoMemoryType(ProducerStep::AllocateImageMemory),
        )?;
        produced.allocation_size = requirements.size;
        produced.memory_type = memory_type;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(HANDLE_TYPE);
        let allocation = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(memory_type)
            .push_next(&mut dedicated)
            .push_next(&mut export);
        // SAFETY: ash 0.38 offers vkAllocateMemory only as an unsafe function. The allocation asks for the size the
        // image requires from a memory type the image allows, is dedicated to the image, and may be exported as an
        // opaque fd, the handle type the image was created with. The chain exists through the call.
        produced.memory = unsafe { raw.allocate_memory(&allocation, None) }
            .map_err(failed_at(ProducerStep::AllocateImageMemory))?;
        // SAFETY: ash 0.38 offers vkBindImageMemory only as an unsafe function. The memory was allocated just above,
        // dedicated to this image, with the size and a memory type the image requires, and the image has no memory
        // bound.
        unsafe { raw.bind_image_memory(image, produced.memory, 0) }
            .map_err(failed_at(ProducerStep::BindImageMemory))?;
        Ok(produced)
    }

    pub(super) fn image(&self) -> vk::Image {
        self.image
    }

    pub(super) fn allocation_size(&self) -> vk::DeviceSize {
        self.allocation_size
    }

    pub(super) fn memory_type_bits(&self) -> Option<u32> {
        1_u32.checked_shl(self.memory_type)
    }

    pub(super) fn export(self) -> Result<OwnedFd, ForeignProducerError> {
        let raw = self.device.raw();
        let external_memory =
            ash::khr::external_memory_fd::Device::new(self.device.instance().ash(), raw);
        let info = vk::MemoryGetFdInfoKHR::default()
            .memory(self.memory)
            .handle_type(HANDLE_TYPE);
        // SAFETY: ash 0.38 offers vkGetMemoryFdKHR only as an unsafe function. The producer device enabled
        // `VK_KHR_external_memory_fd`, and the memory belongs to it and was allocated exportable as an opaque fd.
        let fd = unsafe { external_memory.get_memory_fd(&info) }
            .map_err(failed_at(ProducerStep::ExportMemory))?;
        // SAFETY: A file descriptor returned by the driver can only become owned through this unsafe constructor.
        // vkGetMemoryFdKHR returned a new descriptor that the application owns and nothing else closes.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

impl Drop for ProducedImage<'_> {
    fn drop(&mut self) {
        let raw = self.device.raw();
        // SAFETY: ash 0.38 offers vkDestroyImage only as an unsafe function. The image belongs to the producer device,
        // and the producer drops it only after the submission that wrote it completed, or without submitting. An
        // exported descriptor keeps its own reference to the memory.
        unsafe { raw.destroy_image(self.image, None) };
        // SAFETY: ash 0.38 offers vkFreeMemory only as an unsafe function. The memory belongs to the producer device or
        // is null, and the image bound to it was destroyed just above. The payload stays alive as long as a
        // descriptor exported from it is open.
        unsafe { raw.free_memory(self.memory, None) };
    }
}
