// SPDX-License-Identifier: GPL-3.0-only
use crate::Device;
use ash::vk;

#[derive(Clone, Copy, Debug)]
pub(crate) struct MemoryNeeds {
    pub required: vk::MemoryPropertyFlags,
    pub preferred: vk::MemoryPropertyFlags,
}

impl MemoryNeeds {
    pub(crate) const fn preferring_device_local(required: vk::MemoryPropertyFlags) -> Self {
        Self {
            required,
            preferred: vk::MemoryPropertyFlags::DEVICE_LOCAL,
        }
    }
}

pub(crate) fn find_memory_type(
    device: &Device,
    allowed_types: u32,
    needs: MemoryNeeds,
) -> Option<u32> {
    let memory = device.physical_device().memory_properties();
    let first_with = |properties: vk::MemoryPropertyFlags| {
        (0_u32..)
            .zip(memory.memory_types_as_slice())
            .find(|(index, memory_type)| {
                allowed_types & (1 << index) != 0 && memory_type.property_flags.contains(properties)
            })
            .map(|(index, _)| index)
    };
    first_with(needs.required | needs.preferred).or_else(|| first_with(needs.required))
}
