// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{ReadbackError, ReadbackStep};
use ash::vk;
use lavashell_vulkan::Device;
use std::sync::Arc;

struct ReadbackBuffer {
    device: Arc<Device>,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    size: vk::DeviceSize,
}

struct ReadbackCommandPool {
    device: Arc<Device>,
    pool: vk::CommandPool,
}

pub(crate) struct ReadbackFence {
    device: Arc<Device>,
    fence: vk::Fence,
}

const HOST_READABLE: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::from_raw(
    vk::MemoryPropertyFlags::HOST_VISIBLE.as_raw()
        | vk::MemoryPropertyFlags::HOST_COHERENT.as_raw(),
);

fn host_readable_type(device: &Device, allowed: u32) -> Option<u32> {
    let properties = device.physical_device().memory_properties();
    (0_u32..)
        .zip(properties.memory_types_as_slice())
        .find(|(index, memory_type)| {
            let allowed_here = allowed
                .checked_shr(*index)
                .is_some_and(|bits| bits & 1 == 1);
            allowed_here && memory_type.property_flags.contains(HOST_READABLE)
        })
        .map(|(index, _memory_type)| index)
}

impl ReadbackBuffer {
    fn new(device: &Arc<Device>, size: vk::DeviceSize) -> Result<Self, ReadbackError> {
        let ash = device.ash();
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::TRANSFER_DST)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: ash 0.38 offers vkCreateBuffer only as an unsafe function. The create info describes an exclusive
        // buffer of a size above zero with one valid usage, and the device is alive while `device` exists.
        let buffer = unsafe { ash.create_buffer(&info, None) }
            .map_err(ReadbackError::at(ReadbackStep::CreateBuffer))?;
        // SAFETY: ash 0.38 offers vkGetBufferMemoryRequirements only as an unsafe function. The buffer was created
        // on this device just above.
        let requirements = unsafe { ash.get_buffer_memory_requirements(buffer) };
        let allocated = host_readable_type(device, requirements.memory_type_bits)
            .ok_or(ReadbackError::MemoryType)
            .and_then(|memory_type| {
                let allocation = vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type);
                // SAFETY: ash 0.38 offers vkAllocateMemory only as an unsafe function. The allocation asks for the
                // size the buffer requires from a memory type of this device that the buffer allows.
                unsafe { ash.allocate_memory(&allocation, None) }
                    .map_err(ReadbackError::at(ReadbackStep::AllocateMemory))
            });
        let memory = match allocated {
            Ok(memory) => memory,
            Err(failure) => {
                // SAFETY: ash 0.38 offers vkDestroyBuffer only as an unsafe function. The buffer was created on this
                // device just above, has no memory bound and was never used by a command.
                unsafe { ash.destroy_buffer(buffer, None) };
                return Err(failure);
            }
        };
        let owned = Self {
            device: Arc::clone(device),
            buffer,
            memory,
            size,
        };
        // SAFETY: ash 0.38 offers vkBindBufferMemory only as an unsafe function. The memory was allocated just above
        // with the size and a memory type the requirements of the buffer allow, and the buffer has no memory bound.
        unsafe { ash.bind_buffer_memory(buffer, memory, 0) }
            .map_err(ReadbackError::at(ReadbackStep::BindMemory))?;
        Ok(owned)
    }

    const fn handle(&self) -> vk::Buffer {
        self.buffer
    }

    const fn holds(&self, size: vk::DeviceSize) -> bool {
        self.size >= size
    }

    fn read(&self, size: vk::DeviceSize) -> Result<Vec<u8>, ReadbackError> {
        let length = usize::try_from(size).map_err(|source| ReadbackError::Length {
            bytes: size,
            source,
        })?;
        let ash = self.device.ash();
        // SAFETY: ash 0.38 offers vkMapMemory only as an unsafe function. The memory is host visible and not mapped,
        // and `size` is at most the size of the buffer, which the copy that prepared the read checked.
        let mapped = unsafe { ash.map_memory(self.memory, 0, size, vk::MemoryMapFlags::empty()) }
            .map_err(ReadbackError::at(ReadbackStep::MapMemory))?;
        let mut bytes = vec![0; length];
        // SAFETY: Mapped memory is reachable only through a raw pointer. The mapping covers `length` bytes from
        // `mapped` on and stays valid until the unmap below. The copy that wrote them finished before the fence wait
        // returned, and its barrier made them visible to host reads of coherent memory. The destination is a new
        // vector of `length` bytes outside the mapping.
        unsafe { std::ptr::copy_nonoverlapping(mapped.cast::<u8>(), bytes.as_mut_ptr(), length) };
        // SAFETY: ash 0.38 offers vkUnmapMemory only as an unsafe function. The memory was mapped just above, and no
        // reference into the mapping outlives the copy.
        unsafe { ash.unmap_memory(self.memory) };
        Ok(bytes)
    }
}

impl Drop for ReadbackBuffer {
    fn drop(&mut self) {
        let ash = self.device.ash();
        // SAFETY: ash 0.38 offers vkDestroyBuffer only as an unsafe function. The buffer belongs to this device, and
        // every command that used it finished: a read drops its copy only after the fence of the copy signaled or the
        // device went idle, and leaks the copy when neither wait succeeds.
        unsafe { ash.destroy_buffer(self.buffer, None) };
        // SAFETY: ash 0.38 offers vkFreeMemory only as an unsafe function. The memory belongs to this device, is not
        // mapped, and the buffer bound to it was destroyed just above.
        unsafe { ash.free_memory(self.memory, None) };
    }
}

impl ReadbackCommandPool {
    fn new(device: &Arc<Device>) -> Result<Self, ReadbackError> {
        let info = vk::CommandPoolCreateInfo::default().queue_family_index(device.queue_family());
        // SAFETY: ash 0.38 offers vkCreateCommandPool only as an unsafe function. The queue family is the one the
        // device created its queue in.
        let pool = unsafe { device.ash().create_command_pool(&info, None) }
            .map_err(ReadbackError::at(ReadbackStep::CreateCommandPool))?;
        Ok(Self {
            device: Arc::clone(device),
            pool,
        })
    }

    fn allocate(&self) -> Result<vk::CommandBuffer, ReadbackError> {
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: ash 0.38 offers vkAllocateCommandBuffers only as an unsafe function. The pool belongs to this
        // device and only this thread uses it.
        let buffers = unsafe { self.device.ash().allocate_command_buffers(&info) }
            .map_err(ReadbackError::at(ReadbackStep::AllocateCommands))?;
        (buffers.first().copied()).ok_or(ReadbackError::NoCommandBuffer)
    }

    fn reset(&self) -> Result<(), ReadbackError> {
        // SAFETY: ash 0.38 offers vkResetCommandPool only as an unsafe function. The pool belongs to this device,
        // only the reader that owns it records into it, and the submission of its command buffer completed before
        // the copy that holds the pool was handed back as idle.
        unsafe {
            self.device
                .ash()
                .reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())
        }
        .map_err(ReadbackError::at(ReadbackStep::ResetCommands))
    }
}

impl Drop for ReadbackCommandPool {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyCommandPool only as an unsafe function. The pool belongs to this device,
        // and its command buffer finished: a read drops its copy only after the fence of the copy signaled or the
        // device went idle, and leaks the copy when neither wait succeeds.
        unsafe { self.device.ash().destroy_command_pool(self.pool, None) };
    }
}

impl ReadbackFence {
    fn new(device: &Arc<Device>) -> Result<Self, ReadbackError> {
        // SAFETY: ash 0.38 offers vkCreateFence only as an unsafe function. The create info is the default one of an
        // unsignaled fence.
        let fence = unsafe {
            device
                .ash()
                .create_fence(&vk::FenceCreateInfo::default(), None)
        }
        .map_err(ReadbackError::at(ReadbackStep::CreateFence))?;
        Ok(Self {
            device: Arc::clone(device),
            fence,
        })
    }

    pub(crate) const fn handle(&self) -> vk::Fence {
        self.fence
    }

    fn reset(&self) -> Result<(), ReadbackError> {
        // SAFETY: ash 0.38 offers vkResetFences only as an unsafe function. The fence belongs to this device, and
        // the submission that signaled it completed before the copy that holds the fence was handed back as idle.
        unsafe { self.device.ash().reset_fences(&[self.fence]) }
            .map_err(ReadbackError::at(ReadbackStep::ResetFence))
    }
}

pub(crate) struct ReadbackCopy {
    pool: ReadbackCommandPool,
    commands: vk::CommandBuffer,
    fence: ReadbackFence,
    buffer: ReadbackBuffer,
    size: vk::DeviceSize,
}

impl ReadbackCopy {
    pub(crate) fn new(device: &Arc<Device>, size: vk::DeviceSize) -> Result<Self, ReadbackError> {
        let pool = ReadbackCommandPool::new(device)?;
        let commands = pool.allocate()?;
        Ok(Self {
            pool,
            commands,
            fence: ReadbackFence::new(device)?,
            buffer: ReadbackBuffer::new(device, size)?,
            size,
        })
    }

    pub(crate) fn reuse_for(
        mut self,
        device: &Arc<Device>,
        size: vk::DeviceSize,
    ) -> Result<Self, ReadbackError> {
        self.pool.reset()?;
        self.fence.reset()?;
        if !self.buffer.holds(size) {
            self.buffer = ReadbackBuffer::new(device, size)?;
        }
        Ok(Self { size, ..self })
    }

    pub(crate) const fn commands(&self) -> vk::CommandBuffer {
        self.commands
    }

    pub(crate) const fn fence(&self) -> &ReadbackFence {
        &self.fence
    }

    pub(crate) const fn buffer(&self) -> vk::Buffer {
        self.buffer.handle()
    }

    pub(crate) fn read(&self) -> Result<Vec<u8>, ReadbackError> {
        self.buffer.read(self.size)
    }
}

impl Drop for ReadbackFence {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyFence only as an unsafe function. The fence belongs to this device, and
        // the submission that signals it finished: a read drops its copy only after the fence signaled or the device
        // went idle, and leaks the copy when neither wait succeeds.
        unsafe { self.device.ash().destroy_fence(self.fence, None) };
    }
}
