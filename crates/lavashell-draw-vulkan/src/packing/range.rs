// SPDX-License-Identifier: GPL-3.0-only
use super::outlines::{ClipLists, PackedOutline};
use crate::error::{CountedValue, VulkanDrawError};
use crate::records::{
    BLOCK_WORDS, InstanceRecord, PlacementRecord, WordSpace, Words, word_index, words_of,
};
use crate::staged_uploads::StagedBytes;
use lavashell_draw::{ClipStack, Placement, ShapeId};
use lavashell_vulkan::BufferRangeCopy;
use std::collections::HashMap;
use std::num::NonZeroU64;

#[derive(Default)]
pub(crate) struct RangePack {
    pub(super) words: WordSpace,
    pub(super) instances: Vec<InstanceRecord>,
    pub(super) outline_at: HashMap<ShapeId, PackedOutline>,
    pub(super) clips_at: HashMap<ClipStack, ClipLists>,
    pub(super) placement_at: HashMap<Placement, u32>,
    pub(super) header: Vec<Placement>,
    header_records: usize,
}

const HEADER_RECORDS: usize = BLOCK_WORDS / words_of::<PlacementRecord>();

impl RangePack {
    pub(super) fn restart(&mut self, block: usize) {
        self.words.restart(block * BLOCK_WORDS);
        self.instances.clear();
        self.outline_at.clear();
        self.clips_at.clear();
        self.placement_at.clear();
        self.header.clear();
        self.header_records = 0;
    }

    pub(super) fn restart_leaf(&mut self, block: usize) -> Result<(), VulkanDrawError> {
        self.restart(block);
        self.header_records = HEADER_RECORDS;
        let _header_at_the_first_word: u32 = self
            .words
            .extend(std::iter::repeat_n([0; 4], BLOCK_WORDS))?;
        Ok(())
    }

    pub(super) fn header_record(
        &mut self,
        placement: Placement,
    ) -> Result<Option<u32>, VulkanDrawError> {
        if self.header.len() == self.header_records {
            return Ok(None);
        }
        let at = self.words.at() + self.header.len() * words_of::<PlacementRecord>();
        self.header.push(placement);
        Ok(Some(word_index(at)?))
    }

    pub(super) fn body(&self) -> impl Iterator<Item = Words> {
        self.image().skip(BLOCK_WORDS)
    }

    pub(super) fn body_eq(&self, other: &Self) -> bool {
        self.body().eq(other.body())
    }

    fn instances_block(&self) -> usize {
        self.words.end().div_ceil(BLOCK_WORDS)
    }

    pub(super) fn first_instance(&self) -> Result<u32, VulkanDrawError> {
        u32::try_from(self.instances_block())
            .map_err(VulkanDrawError::range(CountedValue::InstanceCount))
    }

    pub(super) fn end_block(&self) -> usize {
        self.instances_block() + self.instances.len()
    }

    pub(super) fn image(&self) -> impl Iterator<Item = Words> {
        let padding = self.instances_block() * BLOCK_WORDS - self.words.end();
        (self.words.as_slice().iter().copied())
            .chain(std::iter::repeat_n([0; 4], padding))
            .chain(bytemuck::cast_slice(&self.instances).iter().copied())
    }
}

pub(super) fn stage_words(
    staged: &mut StagedBytes,
    writes: &mut Vec<BufferRangeCopy>,
    at: usize,
    words: impl IntoIterator<Item = Words>,
) -> Result<(), VulkanDrawError> {
    let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
    let start = staged.len();
    for word in words {
        staged.append(bytemuck::bytes_of(&word));
    }
    let Some(size) = NonZeroU64::new(u64::try_from(staged.len() - start).map_err(&out_of_range)?)
    else {
        return Ok(());
    };
    writes.push(BufferRangeCopy {
        source_offset: u64::try_from(start).map_err(&out_of_range)?,
        destination_offset: u64::try_from(at * size_of::<Words>()).map_err(out_of_range)?,
        size,
    });
    Ok(())
}
