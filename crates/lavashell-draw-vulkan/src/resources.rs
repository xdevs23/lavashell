// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    Buffer, BufferDescription, BufferMemoryKind, BufferUse, BufferUses, DescriptorPool,
    DescriptorSet, DescriptorSetLayout, Device,
};
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BufferGrowth {
    Kept,
    Replaced,
}

#[derive(Clone, Copy)]
enum Shrinking {
    BelowAQuarterUsed,
    Never,
}

#[derive(Clone)]
pub(crate) struct GrowingBuffer {
    uses: BufferUses,
    memory: BufferMemoryKind,
    shrinking: Shrinking,
    buffer: Option<Arc<Buffer>>,
}

impl Shrinking {
    const fn keeps(self, size: u64, needed: u64, held: u64) -> bool {
        size >= needed
            && match self {
                Self::BelowAQuarterUsed => size / 4 <= held,
                Self::Never => true,
            }
    }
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

    fn new(uses: impl IntoIterator<Item = BufferUse>, memory: BufferMemoryKind) -> Self {
        Self {
            uses: BufferUses::new(uses),
            memory,
            shrinking: Shrinking::BelowAQuarterUsed,
            buffer: None,
        }
    }

    pub(crate) fn never_shrinking(self) -> Self {
        Self {
            shrinking: Shrinking::Never,
            ..self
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
            Some(buffer) if self.shrinking.keeps(buffer.size().get(), needed, held) => {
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

pub(crate) struct SetPool {
    layout: Arc<DescriptorSetLayout>,
    pool: Option<(Arc<DescriptorPool>, NonZeroUsize)>,
}

pub(crate) struct ReservedSets {
    unallocated: Option<(Arc<DescriptorPool>, NonZeroUsize)>,
}

impl SetPool {
    pub(crate) const fn new(layout: Arc<DescriptorSetLayout>) -> Self {
        Self { layout, pool: None }
    }

    pub(crate) fn reserve(&mut self, sets: usize) -> Result<ReservedSets, VulkanDrawError> {
        let Some(sets) = NonZeroUsize::new(sets) else {
            return Ok(ReservedSets { unallocated: None });
        };
        let pool = match &self.pool {
            Some((pool, capacity)) if *capacity >= sets => Arc::clone(pool),
            Some(_) | None => {
                let capacity =
                    (sets.checked_next_power_of_two()).ok_or(VulkanDrawError::TooLarge {
                        value: CountedValue::DescriptorSets,
                    })?;
                let count = (u32::try_from(capacity.get()).and_then(NonZeroU32::try_from))
                    .map_err(VulkanDrawError::range(CountedValue::DescriptorSets))?;
                let pool = DescriptorPool::new(&self.layout, count)
                    .map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
                self.pool = Some((Arc::clone(&pool), capacity));
                pool
            }
        };
        Ok(ReservedSets {
            unallocated: Some((pool, sets)),
        })
    }
}

impl ReservedSets {
    pub(crate) fn allocate(&mut self) -> Result<DescriptorSet, VulkanDrawError> {
        let (pool, left) =
            (self.unallocated.as_ref()).ok_or(VulkanDrawError::UnreservedDescriptorSet)?;
        let set = (pool.allocate()).map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
        self.unallocated = NonZeroUsize::new(left.get() - 1).map(|left| (Arc::clone(pool), left));
        Ok(set)
    }
}

#[cfg(test)]
mod tests;
