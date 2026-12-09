// SPDX-License-Identifier: GPL-3.0-only
use crate::flags::flag_bits;
use crate::js_number::script_number;
use crate::{JsException, WebGpuDevice, WebGpuError};
use lavashell_enum_values::{FlagSet, flag_set};
use send_wrapper::SendWrapper;
use std::num::NonZeroU64;
use std::sync::Arc;
use web_sys::{GpuBuffer, GpuBufferDescriptor, gpu_buffer_usage};

// https://www.w3.org/TR/webgpu/#dom-gpuqueue-writebuffer
pub(crate) const WRITE_ALIGNMENT: u64 = 4;

// https://www.w3.org/TR/webgpu/#dom-gpucommandencoder-copybuffertobuffer
pub(crate) const COPY_ALIGNMENT: u64 = 4;

flag_set!(
    pub enum BufferUse in BufferUses {
        CopySource,
        CopyDestination,
        Index,
        Vertex,
        Uniform,
        Storage,
    }
    pub const ALL;
);

impl BufferUse {
    fn usage_bit(self) -> u32 {
        match self {
            Self::CopySource => gpu_buffer_usage::COPY_SRC,
            Self::CopyDestination => gpu_buffer_usage::COPY_DST,
            Self::Index => gpu_buffer_usage::INDEX,
            Self::Vertex => gpu_buffer_usage::VERTEX,
            Self::Uniform => gpu_buffer_usage::UNIFORM,
            Self::Storage => gpu_buffer_usage::STORAGE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferDescription {
    pub size: NonZeroU64,
    pub uses: BufferUses,
}

pub struct Buffer {
    raw: SendWrapper<GpuBuffer>,
    device: Arc<WebGpuDevice>,
    size: NonZeroU64,
    uses: BufferUses,
}

pub struct BufferWrite<'a> {
    buffer: &'a Buffer,
    script_offset: f64,
    bytes: &'a [u8],
}

impl Buffer {
    pub fn new(
        device: &Arc<WebGpuDevice>,
        description: BufferDescription,
    ) -> Result<Self, WebGpuError> {
        let BufferDescription { size, uses } = description;
        if uses.is_empty() {
            return Err(WebGpuError::BufferWithoutUse);
        }
        let limit = device.limits().max_buffer_size;
        if size.get() > limit {
            return Err(WebGpuError::BufferSize {
                size: size.get(),
                limit,
            });
        }
        let script_size =
            script_number(size.get()).map_err(|source| WebGpuError::BufferSizeNumber {
                size: size.get(),
                source,
            })?;
        let descriptor =
            GpuBufferDescriptor::new_with_f64(script_size, flag_bits(uses, BufferUse::usage_bit));
        let raw = (device.raw().create_buffer(&descriptor))
            .map_err(|thrown| WebGpuError::CreateBuffer(JsException::from(thrown)))?;
        Ok(Self {
            raw: SendWrapper::new(raw),
            device: Arc::clone(device),
            size,
            uses,
        })
    }

    #[must_use]
    pub fn size(&self) -> NonZeroU64 {
        self.size
    }

    #[must_use]
    pub fn uses(&self) -> BufferUses {
        self.uses
    }

    pub fn prepare_write<'a>(
        &'a self,
        offset: u64,
        bytes: &'a [u8],
    ) -> Result<BufferWrite<'a>, WebGpuError> {
        self.require(BufferUse::CopyDestination)?;
        let length = u64::try_from(bytes.len()).map_err(WebGpuError::BufferWriteLength)?;
        if !offset.is_multiple_of(WRITE_ALIGNMENT) || !length.is_multiple_of(WRITE_ALIGNMENT) {
            return Err(WebGpuError::BufferWriteAlignment { offset, length });
        }
        if !self.holds(offset, length) {
            return Err(WebGpuError::BufferWriteRange {
                offset,
                length,
                size: self.size,
            });
        }
        let script_offset = script_number(offset)
            .map_err(|source| WebGpuError::BufferWriteOffsetNumber { offset, source })?;
        Ok(BufferWrite {
            buffer: self,
            script_offset,
            bytes,
        })
    }

    pub(crate) fn holds(&self, offset: u64, length: u64) -> bool {
        offset
            .checked_add(length)
            .is_some_and(|end| end <= self.size.get())
    }

    pub(crate) fn require(&self, required: BufferUse) -> Result<(), WebGpuError> {
        if self.uses.contains(required) {
            Ok(())
        } else {
            Err(WebGpuError::MissingBufferUse {
                required,
                uses: self.uses,
            })
        }
    }

    pub(crate) fn raw(&self) -> &GpuBuffer {
        &self.raw
    }
}

impl BufferWrite<'_> {
    pub fn queue(self) -> Result<(), WebGpuError> {
        let Self {
            buffer,
            script_offset,
            bytes,
        } = self;
        (buffer.device.queue())
            .write_buffer_with_f64_and_u8_slice(&buffer.raw, script_offset, bytes)
            .map_err(|thrown| WebGpuError::WriteBuffer(JsException::from(thrown)))
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.raw.destroy();
    }
}
