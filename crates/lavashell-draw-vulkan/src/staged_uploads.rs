// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::instance_space::ReservedSpace;
use crate::sampled_state::SAMPLED;
use bytemuck::Pod;
use lavashell_draw_shaders::records::Words;
use lavashell_vulkan::{
    Buffer, BufferOffsetAlignment, BufferRangeCopy, ColorFormat, CopyRegion, Image, Recording,
};
use std::ops::Range;
use std::sync::Arc;

pub(crate) struct StagedCopy {
    pub(crate) image: Arc<Image>,
    pub(crate) offset: u64,
    pub(crate) region: CopyRegion,
}

pub(crate) struct SpaceWrites<'frame> {
    pub(crate) space: ReservedSpace,
    pub(crate) writes: &'frame [BufferRangeCopy],
}

pub(crate) struct StagedUploads<'frame> {
    staging: Arc<Buffer>,
    space: SpaceWrites<'frame>,
    copies: Vec<StagedCopy>,
}

pub(crate) struct StagedBytes {
    storage: Vec<u64>,
    len: usize,
    alignment: BufferOffsetAlignment,
}

impl StagedBytes {
    pub(crate) const fn new(alignment: BufferOffsetAlignment) -> Self {
        Self {
            storage: Vec::new(),
            len: 0,
            alignment,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.storage.clear();
        self.len = 0;
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        let bytes: &[u8] = bytemuck::cast_slice(&self.storage);
        &bytes[..self.len]
    }

    pub(crate) const fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn append_words(
        &mut self,
        words: impl IntoIterator<Item = Words>,
    ) -> Result<Range<usize>, VulkanDrawError> {
        let mut words = words.into_iter().peekable();
        if words.peek().is_none() {
            return Ok(self.len..self.len);
        }
        let start = (self.len.checked_next_multiple_of(size_of::<Words>())).ok_or(
            VulkanDrawError::TooLarge {
                value: CountedValue::BufferBytes,
            },
        )?;
        self.extend_to(start);
        for word in words {
            let at = self.len;
            self.occupy(at..at + size_of::<Words>())
                .copy_from_slice(bytemuck::bytes_of(&word));
        }
        Ok(start..self.len)
    }

    pub(crate) fn stage_texels(
        &mut self,
        format: ColorFormat,
        texels: &[u8],
    ) -> Result<u64, VulkanDrawError> {
        let (offset, slot) = self.reserve(format, texels.len())?;
        slot.copy_from_slice(texels);
        Ok(offset)
    }

    pub(crate) fn reserve_texels<Texel: Pod>(
        &mut self,
        format: ColorFormat,
        count: usize,
    ) -> Result<(u64, &mut [Texel]), VulkanDrawError> {
        let mismatch = VulkanDrawError::StagedTexelLayout { format };
        let texel_bytes = usize::try_from(format.texel_bytes())
            .map_err(VulkanDrawError::range(CountedValue::BufferBytes))?;
        if size_of::<Texel>() != texel_bytes {
            return Err(mismatch);
        }
        let bytes = (count.checked_mul(texel_bytes)).ok_or(VulkanDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        })?;
        let (offset, slot) = self.reserve(format, bytes)?;
        let texels = bytemuck::try_cast_slice_mut(slot).map_err(|_misaligned| mismatch)?;
        Ok((offset, texels))
    }

    fn reserve(
        &mut self,
        format: ColorFormat,
        bytes: usize,
    ) -> Result<(u64, &mut [u8]), VulkanDrawError> {
        let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
        let too_large = || VulkanDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        };
        let alignment = (self.alignment.for_format(format))
            .map_err(VulkanDrawError::at(BackendStep::UploadFrameData))?;
        let alignment = usize::try_from(alignment.get()).map_err(&out_of_range)?;
        let start = (self.len.checked_next_multiple_of(alignment)).ok_or_else(too_large)?;
        let end = start.checked_add(bytes).ok_or_else(too_large)?;
        let offset = u64::try_from(start).map_err(out_of_range)?;
        Ok((offset, self.occupy(start..end)))
    }

    fn occupy(&mut self, bytes: Range<usize>) -> &mut [u8] {
        self.extend_to(bytes.end);
        let storage: &mut [u8] = bytemuck::cast_slice_mut(&mut self.storage);
        &mut storage[bytes]
    }

    fn extend_to(&mut self, len: usize) {
        self.storage.resize(len.div_ceil(size_of::<u64>()), 0);
        self.len = len;
    }
}

impl StagedCopy {
    pub(crate) fn record(
        &self,
        recording: &mut Recording,
        staging: &Arc<Buffer>,
    ) -> Result<(), lavashell_vulkan::Error> {
        recording.copy_buffer_range_to_image(staging, self.offset, &self.image, self.region)
    }
}

impl<'frame> StagedUploads<'frame> {
    pub(crate) const fn new(
        staging: Arc<Buffer>,
        space: SpaceWrites<'frame>,
        copies: Vec<StagedCopy>,
    ) -> Self {
        Self {
            staging,
            space,
            copies,
        }
    }

    pub(crate) fn record(&self, recording: &mut Recording) -> Result<(), VulkanDrawError> {
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        let space = &self.space.space;
        if let Some(previous) = &space.carried_from {
            let whole = BufferRangeCopy {
                source_offset: 0,
                destination_offset: 0,
                size: previous.size().min(space.buffer.size()),
            };
            (recording.copy_buffer(previous, &space.buffer, &[whole])).map_err(&record)?;
        }
        (recording.copy_buffer(&self.staging, &space.buffer, self.space.writes))
            .map_err(&record)?;
        for copy in &self.copies {
            (copy.record(recording, &self.staging)).map_err(&record)?;
        }
        for copy in &self.copies {
            recording
                .transition(&copy.image, SAMPLED)
                .map_err(&record)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
