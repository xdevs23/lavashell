// SPDX-License-Identifier: GPL-3.0-only
use crate::buffer::WRITE_ALIGNMENT;
use crate::{Buffer, BufferDescription, BufferUse, BufferUses, WebGpuDevice, WebGpuError};
use lavashell_enum_values::FlagSet;
use std::num::{NonZeroU64, NonZeroUsize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DynamicOffset(u32);

impl DynamicOffset {
    #[must_use]
    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniformUpload {
    Nothing,
    BufferKept,
    BufferReplaced,
}

pub struct DynamicUniforms {
    device: Arc<WebGpuDevice>,
    block_size: NonZeroU64,
    stride: NonZeroUsize,
    staged: Vec<u8>,
    buffer: Option<Buffer>,
}

impl DynamicUniforms {
    pub fn new(device: &Arc<WebGpuDevice>, block_size: NonZeroU64) -> Result<Self, WebGpuError> {
        let limits = device.limits();
        if block_size.get() > limits.max_uniform_buffer_binding_size {
            return Err(WebGpuError::UniformBlockSize {
                size: block_size,
                limit: limits.max_uniform_buffer_binding_size,
            });
        }
        let alignment = u64::from(limits.min_uniform_buffer_offset_alignment.get());
        let stride = (block_size.get())
            .checked_next_multiple_of(alignment)
            .and_then(|aligned| aligned.checked_next_multiple_of(WRITE_ALIGNMENT))
            .and_then(NonZeroU64::new)
            .ok_or(WebGpuError::UniformBlockStrideOverflow(block_size))?;
        Ok(Self {
            device: Arc::clone(device),
            block_size,
            stride: NonZeroUsize::try_from(stride).map_err(WebGpuError::UniformBlockStride)?,
            staged: Vec::new(),
            buffer: None,
        })
    }

    #[must_use]
    pub fn block_size(&self) -> NonZeroU64 {
        self.block_size
    }

    pub fn push(&mut self, block: &[u8]) -> Result<DynamicOffset, WebGpuError> {
        let length = u64::try_from(block.len()).map_err(WebGpuError::UniformBlockLength)?;
        if length > self.block_size.get() {
            return Err(WebGpuError::UniformBlockTooLong {
                length,
                block_size: self.block_size,
            });
        }
        let start = self.staged.len();
        let offset = u32::try_from(start).map_err(WebGpuError::DynamicOffsetRange)?;
        let end =
            (start.checked_add(self.stride.get())).ok_or(WebGpuError::UniformBlocksOverflow)?;
        self.staged.extend_from_slice(block);
        self.staged.resize(end, 0);
        Ok(DynamicOffset(offset))
    }

    pub fn upload(&mut self) -> Result<UniformUpload, WebGpuError> {
        let Some(length) = NonZeroUsize::new(self.staged.len()) else {
            return Ok(UniformUpload::Nothing);
        };
        let needed = NonZeroU64::try_from(length).map_err(WebGpuError::UniformUploadSize)?;
        let (buffer, upload) = match self.buffer.take() {
            Some(buffer) if buffer.size() >= needed => (buffer, UniformUpload::BufferKept),
            current => match self.grown_buffer(needed) {
                Ok(grown) => (grown, UniformUpload::BufferReplaced),
                Err(error) => {
                    self.buffer = current;
                    return Err(error);
                }
            },
        };
        self.buffer.insert(buffer).write(0, &self.staged)?;
        self.staged.clear();
        Ok(upload)
    }

    #[must_use]
    pub fn buffer(&self) -> Option<&Buffer> {
        self.buffer.as_ref()
    }

    fn grown_buffer(&self, needed: NonZeroU64) -> Result<Buffer, WebGpuError> {
        let limit = self.device.limits().max_buffer_size;
        let size = needed
            .checked_next_power_of_two()
            .filter(|doubled| doubled.get() <= limit)
            .unwrap_or(needed);
        Buffer::new(
            &self.device,
            BufferDescription {
                size,
                uses: BufferUses::new([BufferUse::Uniform, BufferUse::CopyDestination]),
            },
        )
    }
}
