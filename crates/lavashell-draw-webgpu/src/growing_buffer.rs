// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, WebGpuDrawError};
use crate::instance_buffer::ReservedSpace;
use lavashell_draw_gpu::{CapacityLimit, HeldBuffer};
use lavashell_enum_values::FlagSet;
use lavashell_webgpu::{
    Buffer, BufferDescription, BufferUse, BufferUses, DeviceLimits, STORAGE_BINDING_ALIGNMENT,
    WebGpuDevice,
};
use std::num::NonZeroU64;
use std::sync::Arc;

#[derive(Clone, Copy)]
enum BoundAs {
    Storage,
    UniformBlocks,
}

#[derive(Clone)]
pub(crate) struct GrowingBuffer {
    uses: BufferUses,
    bound_as: BoundAs,
    held: HeldBuffer<Buffer>,
}

impl BoundAs {
    fn limit(self, limits: &DeviceLimits) -> Option<CapacityLimit> {
        match self {
            Self::Storage => CapacityLimit::tightest(
                [
                    limits.max_buffer_size,
                    limits.max_storage_buffer_binding_size,
                ],
                STORAGE_BINDING_ALIGNMENT,
            ),
            Self::UniformBlocks => {
                CapacityLimit::tightest([limits.max_buffer_size], NonZeroU64::MIN)
            }
        }
    }
}

fn create(
    device: &Arc<WebGpuDevice>,
    uses: BufferUses,
) -> impl FnOnce(NonZeroU64) -> Result<Arc<Buffer>, WebGpuDrawError> {
    move |size| {
        let buffer = Buffer::new(device, BufferDescription { size, uses })
            .map_err(WebGpuDrawError::at(BackendStep::UploadFrameData))?;
        Ok(Arc::new(buffer))
    }
}

impl GrowingBuffer {
    pub(crate) fn storage_of<Element>() -> Self {
        Self {
            uses: BufferUses::new([BufferUse::Storage, BufferUse::CopyDestination]),
            bound_as: BoundAs::Storage,
            held: HeldBuffer::new(size_of::<Element>()),
        }
    }

    pub(crate) fn uniform_blocks() -> Self {
        Self {
            uses: BufferUses::new([BufferUse::Uniform, BufferUse::CopyDestination]),
            bound_as: BoundAs::UniformBlocks,
            held: HeldBuffer::new(0).never_shrinking(),
        }
    }

    pub(crate) fn carried_on_growth(self) -> Self {
        Self {
            uses: self.uses.with(BufferUse::CopySource),
            held: self.held.never_shrinking(),
            ..self
        }
    }

    pub(crate) fn with_room(
        &mut self,
        device: &Arc<WebGpuDevice>,
        bytes: usize,
    ) -> Result<Arc<Buffer>, WebGpuDrawError> {
        let limit = self.bound_as.limit(device.limits());
        let room = self
            .held
            .with_room(bytes, limit, create(device, self.uses))?;
        Ok(room.buffer)
    }

    pub(crate) fn reserve(
        &mut self,
        device: &Arc<WebGpuDevice>,
        bytes: usize,
    ) -> Result<ReservedSpace, WebGpuDrawError> {
        let limit = self.bound_as.limit(device.limits());
        self.held.reserve(bytes, limit, create(device, self.uses))
    }
}
