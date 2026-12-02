// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::instance_space::ReservedSpace;
use crate::sampled_state::SAMPLED;
use lavashell_vulkan::{
    Buffer, BufferOffsetAlignment, BufferRangeCopy, ColorFormat, CopyRegion, Image, Recording,
};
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
    bytes: Vec<u8>,
    alignment: BufferOffsetAlignment,
}

impl StagedBytes {
    pub(crate) const fn new(alignment: BufferOffsetAlignment) -> Self {
        Self {
            bytes: Vec::new(),
            alignment,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.bytes.clear();
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn len(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn stage_texels(
        &mut self,
        format: ColorFormat,
        texels: &[u8],
    ) -> Result<u64, VulkanDrawError> {
        let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
        let alignment = (self.alignment.for_format(format))
            .map_err(VulkanDrawError::at(BackendStep::UploadFrameData))?;
        let alignment = usize::try_from(alignment.get()).map_err(&out_of_range)?;
        let start = (self.bytes.len().checked_next_multiple_of(alignment)).ok_or(
            VulkanDrawError::TooLarge {
                value: CountedValue::BufferBytes,
            },
        )?;
        self.bytes.resize(start, 0);
        self.bytes.extend_from_slice(texels);
        u64::try_from(start).map_err(out_of_range)
    }
}

impl Extend<u8> for StagedBytes {
    fn extend<Bytes: IntoIterator<Item = u8>>(&mut self, bytes: Bytes) {
        self.bytes.extend(bytes);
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
            recording
                .copy_buffer_range_to_image(&self.staging, copy.offset, &copy.image, copy.region)
                .map_err(&record)?;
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
