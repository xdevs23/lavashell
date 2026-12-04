// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    Buffer, BufferDescription, BufferMemoryKind, BufferUse, BufferUses, DescriptorPool,
    DescriptorSetLayout, Device,
};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BufferGrowth {
    Kept,
    Replaced,
}

#[derive(Clone)]
pub(crate) struct GrowingBuffer {
    uses: BufferUses,
    memory: BufferMemoryKind,
    buffer: Option<Arc<Buffer>>,
}

impl GrowingBuffer {
    pub(crate) fn storage() -> Self {
        Self::new([BufferUse::Storage], BufferMemoryKind::HostUpload)
    }

    pub(crate) fn storage_written_by_copies() -> Self {
        Self::new(BufferUse::ALL, BufferMemoryKind::DeviceLocal)
    }

    pub(crate) fn staging() -> Self {
        Self::new([BufferUse::TransferSource], BufferMemoryKind::HostUpload)
    }

    pub(crate) fn readback() -> Self {
        Self::new(
            [BufferUse::TransferDestination],
            BufferMemoryKind::HostReadback,
        )
    }

    fn new(uses: impl IntoIterator<Item = BufferUse>, memory: BufferMemoryKind) -> Self {
        Self {
            uses: BufferUses::new(uses),
            memory,
            buffer: None,
        }
    }

    pub(crate) const fn current(&self) -> Option<&Arc<Buffer>> {
        self.buffer.as_ref()
    }

    pub(crate) fn with_room(
        &mut self,
        device: &Arc<Device>,
        bytes: usize,
    ) -> Result<(Arc<Buffer>, BufferGrowth), VulkanDrawError> {
        let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
        let needed = bytes
            .max(1)
            .checked_next_power_of_two()
            .ok_or(VulkanDrawError::TooLarge {
                value: CountedValue::BufferBytes,
            })?;
        let needed = u64::try_from(needed).map_err(&out_of_range)?;
        let held = u64::try_from(bytes).map_err(&out_of_range)?;
        match &self.buffer {
            Some(buffer) if holds_without_waste(buffer.size().get(), held, needed) => {
                Ok((Arc::clone(buffer), BufferGrowth::Kept))
            }
            Some(_) | None => {
                let description = BufferDescription {
                    size: NonZeroU64::try_from(needed).map_err(out_of_range)?,
                    uses: self.uses,
                    memory: self.memory,
                };
                let buffer = Buffer::new(device, description)
                    .map_err(VulkanDrawError::at(BackendStep::UploadFrameData))?;
                self.buffer = Some(Arc::clone(&buffer));
                Ok((buffer, BufferGrowth::Replaced))
            }
        }
    }

    pub(crate) fn upload(
        &mut self,
        device: &Arc<Device>,
        bytes: &[u8],
    ) -> Result<(Arc<Buffer>, BufferGrowth), VulkanDrawError> {
        let (buffer, growth) = self.with_room(device, bytes.len())?;
        buffer
            .write(0, bytes)
            .map_err(VulkanDrawError::at(BackendStep::UploadFrameData))?;
        Ok((buffer, growth))
    }
}

fn holds_without_waste(size: u64, held: u64, needed: u64) -> bool {
    size >= needed && size / 4 <= held
}

pub(crate) struct SetPool {
    layout: Arc<DescriptorSetLayout>,
    pool: Option<(Arc<DescriptorPool>, usize)>,
}

impl SetPool {
    pub(crate) const fn new(layout: Arc<DescriptorSetLayout>) -> Self {
        Self { layout, pool: None }
    }

    pub(crate) fn reserve(&mut self, sets: usize) -> Result<Arc<DescriptorPool>, VulkanDrawError> {
        if let Some((pool, capacity)) = &self.pool
            && *capacity >= sets
        {
            return Ok(Arc::clone(pool));
        }
        let out_of_range = VulkanDrawError::range(CountedValue::DescriptorSets);
        let capacity =
            sets.max(1)
                .checked_next_power_of_two()
                .ok_or(VulkanDrawError::TooLarge {
                    value: CountedValue::DescriptorSets,
                })?;
        let count = NonZeroU32::try_from(u32::try_from(capacity).map_err(&out_of_range)?)
            .map_err(out_of_range)?;
        let pool = DescriptorPool::new(&self.layout, count)
            .map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
        self.pool = Some((Arc::clone(&pool), capacity));
        Ok(pool)
    }
}

#[cfg(test)]
mod tests;
