// SPDX-License-Identifier: GPL-3.0-only
use crate::error::VulkanDrawError;
use crate::resources::{BufferGrowth, GrowingBuffer};
use lavashell_draw_gpu::InstanceSpace;
use lavashell_vulkan::{Buffer, Device, ExternalSampling};
use std::sync::Arc;

pub(crate) type DeviceInstanceSpace = InstanceSpace<ExternalSampling, GrowingBuffer>;

pub(crate) struct ReservedSpace {
    pub(crate) buffer: Arc<Buffer>,
    pub(crate) carried_from: Option<Arc<Buffer>>,
}

pub(crate) fn device_instance_space() -> DeviceInstanceSpace {
    InstanceSpace::new(GrowingBuffer::storage_written_by_copies().never_shrinking())
}

pub(crate) fn reserve_space(
    space: &mut DeviceInstanceSpace,
    device: &Arc<Device>,
    bytes: usize,
) -> Result<ReservedSpace, VulkanDrawError> {
    let drawing = space.drawing_buffer();
    let previous = drawing.current().cloned();
    let (buffer, growth) = drawing.with_room(device, bytes)?;
    Ok(ReservedSpace {
        buffer,
        carried_from: previous.filter(|_| growth == BufferGrowth::Replaced),
    })
}

#[cfg(test)]
mod tests;
