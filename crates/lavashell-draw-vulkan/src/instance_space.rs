// SPDX-License-Identifier: GPL-3.0-only
use crate::error::VulkanDrawError;
use crate::packing::PackedLeaf;
use crate::resources::{BufferGrowth, GrowingBuffer};
use lavashell_draw::LeafId;
use lavashell_draw_shaders::records::PlacementRecord;
use lavashell_vulkan::{Buffer, Device};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LeafKey {
    pub(crate) id: LeafId,
    pub(crate) occurrence: usize,
}

#[derive(Clone)]
pub(crate) struct ResidentLeaf {
    pub(crate) blocks: Range<usize>,
    pub(crate) header: Vec<PlacementRecord>,
    pub(crate) packed: Option<Arc<PackedLeaf>>,
    body_written_in: Option<u64>,
}

#[derive(Clone)]
struct HeldSpace {
    buffer: GrowingBuffer,
    leaves: HashMap<LeafKey, ResidentLeaf>,
    free: Vec<Range<usize>>,
    end: usize,
}

pub(crate) struct InstanceSpace {
    submitted: HeldSpace,
    drawing: HeldSpace,
}

pub(crate) struct ReservedSpace {
    pub(crate) buffer: Arc<Buffer>,
    pub(crate) carried_from: Option<Arc<Buffer>>,
}

impl ResidentLeaf {
    pub(crate) const fn unwritten(blocks: Range<usize>) -> Self {
        Self {
            blocks,
            header: Vec::new(),
            packed: None,
            body_written_in: None,
        }
    }

    pub(crate) fn wrote_body(&mut self, body_kept: bool, frame: u64) {
        if !body_kept || self.body_written_in.is_none() {
            self.body_written_in = Some(frame);
        }
    }

    pub(crate) fn body_written_before(&self, frame: u64) -> bool {
        self.body_written_in.is_some_and(|written| written < frame)
    }
}

impl InstanceSpace {
    pub(crate) fn new() -> Self {
        let empty = HeldSpace {
            buffer: GrowingBuffer::storage_written_by_copies().never_shrinking(),
            leaves: HashMap::new(),
            free: Vec::new(),
            end: 0,
        };
        Self {
            submitted: empty.clone(),
            drawing: empty,
        }
    }

    pub(crate) fn start_frame(&mut self) {
        self.drawing.clone_from(&self.submitted);
    }

    pub(crate) fn commit_frame(&mut self) {
        std::mem::swap(&mut self.submitted, &mut self.drawing);
    }

    pub(crate) const fn end(&self) -> usize {
        self.drawing.end
    }

    pub(crate) fn keep_leaves(&mut self, kept: impl Fn(&LeafKey) -> bool) {
        let released: Vec<_> = (self.drawing.leaves)
            .extract_if(|key, _| !kept(key))
            .map(|(_, leaf)| leaf.blocks)
            .collect();
        for blocks in released {
            self.release(blocks);
        }
    }

    pub(crate) fn take_leaf(&mut self, key: &LeafKey) -> Option<ResidentLeaf> {
        self.drawing.leaves.remove(key)
    }

    pub(crate) fn hold_leaf(&mut self, key: LeafKey, leaf: ResidentLeaf) {
        let _no_leaf_of_the_key_is_held_while_it_is_packed = self.drawing.leaves.insert(key, leaf);
    }

    pub(crate) fn allocate(&mut self, blocks: usize) -> usize {
        self.drawing.allocate(blocks)
    }

    pub(crate) fn release(&mut self, blocks: Range<usize>) {
        self.drawing.release(blocks);
    }

    pub(crate) fn reserve(
        &mut self,
        device: &Arc<Device>,
        bytes: usize,
    ) -> Result<ReservedSpace, VulkanDrawError> {
        let previous = self.drawing.buffer.current().cloned();
        let (buffer, growth) = self.drawing.buffer.with_room(device, bytes)?;
        Ok(ReservedSpace {
            buffer,
            carried_from: previous.filter(|_| growth == BufferGrowth::Replaced),
        })
    }
}

impl HeldSpace {
    fn allocate(&mut self, blocks: usize) -> usize {
        let Some(at) = self.free.iter().position(|hole| hole.len() >= blocks) else {
            let start = self.end;
            self.end += blocks;
            return start;
        };
        let start = self.free[at].start;
        self.free[at].start += blocks;
        if self.free[at].is_empty() {
            let _filled_hole = self.free.remove(at);
        }
        start
    }

    fn release(&mut self, blocks: Range<usize>) {
        let at = self.free.partition_point(|hole| hole.start < blocks.start);
        self.free.insert(at, blocks);
        self.free.dedup_by(|later, earlier| {
            let adjacent = earlier.end == later.start;
            if adjacent {
                earlier.end = later.end;
            }
            adjacent
        });
        if let Some(last) = self.free.pop_if(|hole| hole.end == self.end) {
            self.end = last.start;
        }
    }
}

#[cfg(test)]
mod tests;
