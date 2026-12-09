// SPDX-License-Identifier: GPL-3.0-only
use crate::packing::PackedLeaf;
use lavashell_draw::LeafId;
use lavashell_draw_shaders::records::PlacementRecord;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LeafKey {
    pub(crate) id: LeafId,
    pub(crate) occurrence: usize,
}

pub(crate) struct ResidentLeaf<Sampling> {
    pub(crate) blocks: Range<usize>,
    pub(crate) header: Vec<PlacementRecord>,
    pub(crate) packed: Option<Arc<PackedLeaf<Sampling>>>,
    body_written_in: Option<u64>,
}

struct HeldSpace<Sampling, Buffer> {
    buffer: Buffer,
    leaves: HashMap<LeafKey, ResidentLeaf<Sampling>>,
    free: Vec<Range<usize>>,
    end: usize,
}

pub struct InstanceSpace<Sampling, Buffer> {
    submitted: HeldSpace<Sampling, Buffer>,
    drawing: HeldSpace<Sampling, Buffer>,
}

impl<Sampling> Clone for ResidentLeaf<Sampling> {
    fn clone(&self) -> Self {
        Self {
            blocks: self.blocks.clone(),
            header: self.header.clone(),
            packed: self.packed.clone(),
            body_written_in: self.body_written_in,
        }
    }
}

impl<Sampling, Buffer: Clone> Clone for HeldSpace<Sampling, Buffer> {
    fn clone(&self) -> Self {
        Self {
            buffer: self.buffer.clone(),
            leaves: self.leaves.clone(),
            free: self.free.clone(),
            end: self.end,
        }
    }
}

impl<Sampling> ResidentLeaf<Sampling> {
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

impl<Sampling, Buffer: Clone> InstanceSpace<Sampling, Buffer> {
    pub fn new(buffer: Buffer) -> Self {
        let empty = HeldSpace {
            buffer,
            leaves: HashMap::new(),
            free: Vec::new(),
            end: 0,
        };
        Self {
            submitted: empty.clone(),
            drawing: empty,
        }
    }

    pub fn start_frame(&mut self) {
        self.drawing.clone_from(&self.submitted);
    }

    pub fn commit_frame(&mut self) {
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

    pub(crate) fn take_leaf(&mut self, key: &LeafKey) -> Option<ResidentLeaf<Sampling>> {
        self.drawing.leaves.remove(key)
    }

    pub(crate) fn hold_leaf(&mut self, key: LeafKey, leaf: ResidentLeaf<Sampling>) {
        self.drawing.leaves.extend([(key, leaf)]);
    }

    pub(crate) fn allocate(&mut self, blocks: usize) -> usize {
        self.drawing.allocate(blocks)
    }

    pub(crate) fn release(&mut self, blocks: Range<usize>) {
        self.drawing.release(blocks);
    }

    pub const fn drawing_buffer(&mut self) -> &mut Buffer {
        &mut self.drawing.buffer
    }
}

impl<Sampling, Buffer> HeldSpace<Sampling, Buffer> {
    fn allocate(&mut self, blocks: usize) -> usize {
        let Some(at) = self.free.iter().position(|hole| hole.len() >= blocks) else {
            let start = self.end;
            self.end += blocks;
            return start;
        };
        let start = self.free[at].start;
        self.free[at].start += blocks;
        self.free.retain(|hole| !hole.is_empty());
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
