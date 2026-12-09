// SPDX-License-Identifier: GPL-3.0-only
use crate::buffer::WRITE_ALIGNMENT;
use crate::{Buffer, BufferWrite, WebGpuDevice, WebGpuError};
use std::num::{NonZeroU64, NonZeroUsize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DynamicOffset(u32);

impl DynamicOffset {
    #[must_use]
    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UniformBlockLayout {
    block_size: NonZeroU64,
    stride: NonZeroUsize,
}

pub struct UniformBlocks {
    layout: UniformBlockLayout,
    staged: Vec<u8>,
}

impl UniformBlocks {
    pub fn push(&mut self, block: &[u8]) -> Result<DynamicOffset, WebGpuError> {
        let block_size = self.layout.block_size;
        let length = u64::try_from(block.len()).map_err(WebGpuError::UniformBlockLength)?;
        if length > block_size.get() {
            return Err(WebGpuError::UniformBlockTooLong { length, block_size });
        }
        let start = self.staged.len();
        let offset = u32::try_from(start).map_err(WebGpuError::DynamicOffsetRange)?;
        let end = (start.checked_add(self.layout.stride.get()))
            .ok_or(WebGpuError::UniformBlocksOverflow)?;
        self.staged.extend_from_slice(block);
        self.staged.resize(end, 0);
        Ok(DynamicOffset(offset))
    }

    #[must_use]
    pub fn staged_bytes(&self) -> usize {
        self.staged.len()
    }
}

impl UniformBlockLayout {
    pub fn new(device: &WebGpuDevice, block_size: NonZeroU64) -> Result<Self, WebGpuError> {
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
            block_size,
            stride: NonZeroUsize::try_from(stride).map_err(WebGpuError::UniformBlockStride)?,
        })
    }

    #[must_use]
    pub fn block_size(self) -> NonZeroU64 {
        self.block_size
    }

    #[must_use]
    pub fn blocks(self) -> UniformBlocks {
        UniformBlocks {
            layout: self,
            staged: Vec::new(),
        }
    }

    pub fn prepare_write<'a>(
        self,
        buffer: &'a Buffer,
        blocks: &'a UniformBlocks,
    ) -> Result<Option<BufferWrite<'a>>, WebGpuError> {
        if blocks.layout != self {
            return Err(WebGpuError::UniformBlocksOfOtherLayout);
        }
        if blocks.staged.is_empty() {
            return Ok(None);
        }
        buffer.prepare_write(0, &blocks.staged).map(Some)
    }
}
