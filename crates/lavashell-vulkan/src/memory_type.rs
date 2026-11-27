// SPDX-License-Identifier: GPL-3.0-only
use crate::Device;
use ash::vk;

pub(crate) fn find_memory_type(
    device: &Device,
    allowed_types: u32,
    properties: vk::MemoryPropertyFlags,
) -> Option<u32> {
    let memory = device.physical_device().memory_properties();
    (0_u32..)
        .zip(memory.memory_types_as_slice())
        .find(|(index, memory_type)| {
            allowed_types & (1 << index) != 0 && memory_type.property_flags.contains(properties)
        })
        .map(|(index, _)| index)
}
