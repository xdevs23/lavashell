// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::instance_space::ReservedSpace;
use crate::recorder::SAMPLED;
use lavashell_vulkan::{Buffer, BufferRangeCopy, ColorFormat, CopyRegion, Image, Recording};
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

pub(crate) fn stage_texels(
    staged: &mut Vec<u8>,
    format: ColorFormat,
    texels: &[u8],
) -> Result<u64, VulkanDrawError> {
    let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
    let texel_bytes = usize::try_from(format.texel_bytes()).map_err(&out_of_range)?;
    staged.resize(staged.len().next_multiple_of(texel_bytes), 0);
    let offset = u64::try_from(staged.len()).map_err(out_of_range)?;
    staged.extend_from_slice(texels);
    Ok(offset)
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
