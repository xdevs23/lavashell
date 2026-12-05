// SPDX-License-Identifier: GPL-3.0-only
use super::staged_planes::StagedPlanes;
use super::{ForeignProducerError, ProducerDevice, ProducerStep, failed_at};
use crate::memory_type::host_readable_memory_type;
use ash::vk;
use lavashell_vulkan::Device;

pub(super) struct Staging<'d> {
    device: &'d ProducerDevice,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
}

impl<'d> Staging<'d> {
    pub(super) fn filled(
        consumer: &Device,
        device: &'d ProducerDevice,
        staged: &StagedPlanes,
    ) -> Result<Self, ForeignProducerError> {
        let size = staged.size().get();
        let bytes = staged.bytes();
        let raw = device.raw();
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: ash 0.38 offers vkCreateBuffer only as an unsafe function. The create info describes an exclusive
        // buffer with one valid usage, of the size of the staged planes, which `StagedPlanes` holds as a nonzero size,
        // and the producer device is live.
        let buffer = unsafe { raw.create_buffer(&info, None) }
            .map_err(failed_at(ProducerStep::CreateStagingBuffer))?;
        let mut staging = Self {
            device,
            buffer,
            memory: vk::DeviceMemory::null(),
        };
        // SAFETY: ash 0.38 offers vkGetBufferMemoryRequirements only as an unsafe function. The buffer was created on
        // this device just above.
        let requirements = unsafe { raw.get_buffer_memory_requirements(buffer) };
        let memory_type = host_readable_memory_type(consumer, requirements.memory_type_bits)
            .ok_or(ForeignProducerError::NoMemoryType(
                ProducerStep::AllocateStagingMemory,
            ))?;
        let allocation = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(memory_type);
        // SAFETY: ash 0.38 offers vkAllocateMemory only as an unsafe function. The allocation asks for the size the
        // buffer requires from a memory type the buffer allows, of the physical device the producer device runs on.
        staging.memory = unsafe { raw.allocate_memory(&allocation, None) }
            .map_err(failed_at(ProducerStep::AllocateStagingMemory))?;
        // SAFETY: ash 0.38 offers vkBindBufferMemory only as an unsafe function. The memory was allocated just above
        // with the size and a memory type the buffer requires, and the buffer has no memory bound.
        unsafe { raw.bind_buffer_memory(buffer, staging.memory, 0) }
            .map_err(failed_at(ProducerStep::BindStagingMemory))?;
        // SAFETY: ash 0.38 offers vkMapMemory only as an unsafe function. The memory is host visible, holds at least
        // `size` bytes, which `StagedPlanes` holds as a nonzero size, and is not mapped.
        let mapped =
            unsafe { raw.map_memory(staging.memory, 0, size, vk::MemoryMapFlags::empty()) }
                .map_err(failed_at(ProducerStep::MapStagingMemory))?;
        // SAFETY: Mapped memory is reachable only through a raw pointer. The mapping covers `size` bytes from `mapped`
        // on, which `StagedPlanes` holds as the length of `bytes`, and stays valid until the unmap below. The memory is
        // host coherent, and no submission reads it yet. The source is a slice outside the mapping.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.cast::<u8>(), bytes.len()) };
        // SAFETY: ash 0.38 offers vkUnmapMemory only as an unsafe function. The memory was mapped just above, and no
        // reference into the mapping outlives the copy.
        unsafe { raw.unmap_memory(staging.memory) };
        Ok(staging)
    }

    pub(super) fn buffer(&self) -> vk::Buffer {
        self.buffer
    }
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        let raw = self.device.raw();
        // SAFETY: ash 0.38 offers vkDestroyBuffer only as an unsafe function. The buffer belongs to the producer
        // device, and the producer drops it only after the submission that read it completed, or without submitting.
        unsafe { raw.destroy_buffer(self.buffer, None) };
        // SAFETY: ash 0.38 offers vkFreeMemory only as an unsafe function. The memory belongs to the producer device or
        // is null, is not mapped, and the buffer bound to it was destroyed just above.
        unsafe { raw.free_memory(self.memory, None) };
    }
}
