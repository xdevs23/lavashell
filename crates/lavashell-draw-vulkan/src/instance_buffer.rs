// SPDX-License-Identifier: GPL-3.0-only
use crate::error::VulkanDrawError;
use crate::resources::GrowingBuffer;
use lavashell_draw_gpu::InstanceSpace;
use lavashell_vulkan::{Buffer, Device, ExternalSampling};
use std::sync::Arc;

pub(crate) type DeviceInstanceSpace = InstanceSpace<ExternalSampling, GrowingBuffer>;

pub(crate) type ReservedSpace = lavashell_draw_gpu::ReservedSpace<Buffer>;

pub(crate) fn device_instance_space() -> DeviceInstanceSpace {
    InstanceSpace::new(GrowingBuffer::storage_written_by_copies().never_shrinking())
}

pub(crate) fn reserve_space(
    space: &mut DeviceInstanceSpace,
    device: &Arc<Device>,
    bytes: usize,
) -> Result<ReservedSpace, VulkanDrawError> {
    space.drawing_buffer().reserve(device, bytes)
}
