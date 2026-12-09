// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebGpuDrawError;
use crate::growing_buffer::GrowingBuffer;
use crate::steps::ExternalSampling;
use lavashell_draw_gpu::InstanceSpace;
use lavashell_draw_shaders::records::Words;
use lavashell_webgpu::{Buffer, WebGpuDevice};
use std::sync::Arc;

pub(crate) type DeviceInstanceSpace = InstanceSpace<ExternalSampling, GrowingBuffer>;

pub(crate) type ReservedSpace = lavashell_draw_gpu::ReservedSpace<Buffer>;

pub(crate) fn device_instance_space() -> DeviceInstanceSpace {
    InstanceSpace::new(GrowingBuffer::storage_of::<Words>().carried_on_growth())
}

pub(crate) fn reserve_space(
    space: &mut DeviceInstanceSpace,
    device: &Arc<WebGpuDevice>,
    bytes: usize,
) -> Result<ReservedSpace, WebGpuDrawError> {
    space.drawing_buffer().reserve(device, bytes)
}
