// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::instance_buffer::ReservedSpace;
use crate::sampled_state::SAMPLED;
use lavashell_draw_gpu::{CountedValue, SpaceWrite, TexelStaging};
use lavashell_vulkan::{
    Buffer, BufferOffsetAlignment, BufferRangeCopy, ColorFormat, CopyRegion, Image, Recording,
};
use std::num::NonZeroUsize;
use std::sync::Arc;

pub(crate) struct StagedCopy {
    pub(crate) image: Arc<Image>,
    pub(crate) offset: u64,
    pub(crate) region: CopyRegion,
}

pub(crate) struct SpaceWrites {
    space: ReservedSpace,
    writes: Vec<BufferRangeCopy>,
}

pub(crate) struct StagedUploads {
    staging: Arc<Buffer>,
    space: SpaceWrites,
    copies: Vec<StagedCopy>,
}

pub(crate) fn texel_staging(
    alignment: BufferOffsetAlignment,
    format: ColorFormat,
) -> Result<TexelStaging, VulkanDrawError> {
    let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
    let offset_alignment = (alignment.for_format(format))
        .map_err(VulkanDrawError::at(BackendStep::UploadFrameData))?;
    Ok(TexelStaging {
        texel_bytes: usize::try_from(format.texel_bytes()).map_err(&out_of_range)?,
        offset_alignment: NonZeroUsize::try_from(offset_alignment).map_err(out_of_range)?,
    })
}

const fn buffer_range_copy(write: &SpaceWrite) -> BufferRangeCopy {
    BufferRangeCopy {
        source_offset: write.source_offset,
        destination_offset: write.destination_offset,
        size: write.size,
    }
}

impl SpaceWrites {
    pub(crate) fn new(space: ReservedSpace, writes: &[SpaceWrite]) -> Self {
        Self {
            space,
            writes: writes.iter().map(buffer_range_copy).collect(),
        }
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

impl StagedUploads {
    pub(crate) const fn new(
        staging: Arc<Buffer>,
        space: SpaceWrites,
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
        (recording.copy_buffer(&self.staging, &space.buffer, &self.space.writes))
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
