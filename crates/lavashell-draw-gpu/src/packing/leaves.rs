// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::OpPiece;
use super::leaf_inputs::LeafInput;
use super::range::{RangePack, stage_words};
use super::{FrameData, Packing, RangeId};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::instance_space::{InstanceSpace, LeafKey, ResidentLeaf};
use lavashell_draw::{ExecutionPlan, FramesInFlight, LeafId, PlannedLeaf, PrimitiveOp};
use lavashell_draw_shaders::records::{BLOCK_WORDS, PlacementRecord, Words, words_of};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) struct PlacedLeaf<Sampling> {
    key: LeafKey,
    resident: ResidentLeaf<Sampling>,
    packed: Arc<PackedLeaf<Sampling>>,
}

pub(crate) struct PackedLeaf<Sampling> {
    ops: Vec<PrimitiveOp>,
    inputs: Vec<LeafInput<Sampling>>,
    pieces: Vec<Vec<OpPiece<Sampling>>>,
    range: RangePack,
}

impl<Sampling: ExternalSamplingKey> PlacedLeaf<Sampling> {
    pub(super) fn range(&self) -> &RangePack {
        &self.packed.range
    }

    fn keeps_the_held_packing(&self) -> bool {
        (self.resident.packed.as_ref()).is_some_and(|held| {
            Arc::ptr_eq(held, &self.packed) || held.range.body_eq(&self.packed.range)
        })
    }
}

fn leaf_keys(leaves: &[PlannedLeaf]) -> Vec<LeafKey> {
    let mut occurrences: HashMap<&LeafId, usize> = HashMap::new();
    (leaves.iter())
        .map(|leaf| {
            let occurrence = occurrences.entry(leaf.id()).or_default();
            let key = LeafKey {
                id: leaf.id().clone(),
                occurrence: *occurrence,
            };
            *occurrence += 1;
            key
        })
        .collect()
}

impl<Sampling: ExternalSamplingKey> FrameData<Sampling> {
    pub(super) fn leaf_pieces(
        &self,
        plan: &ExecutionPlan,
        op: usize,
    ) -> Option<Vec<OpPiece<Sampling>>> {
        let leaves = plan.leaves();
        let index = leaves.partition_point(|leaf| leaf.ops().end <= op);
        let leaf = leaves.get(index).filter(|leaf| leaf.ops().contains(&op))?;
        let packed = &self.leaves.get(index)?.packed;
        let mut pieces = packed.pieces.get(op - leaf.ops().start)?.clone();
        for piece in &mut pieces {
            piece.range = RangeId::Leaf(index);
        }
        Some(pieces)
    }
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn place_leaves<Buffer: Clone>(
        &mut self,
        plan: &ExecutionPlan,
        space: &mut InstanceSpace<Sampling, Buffer>,
    ) -> Result<(), GpuDrawError> {
        let keys = leaf_keys(plan.leaves());
        let planned: HashSet<LeafKey> = keys.iter().cloned().collect();
        space.keep_leaves(|key| planned.contains(key));
        for (index, (leaf, key)) in plan.leaves().iter().zip(keys).enumerate() {
            let ops = &plan.ops()[leaf.ops()];
            let held = space.take_leaf(&key);
            let unchanged = (held.as_ref())
                .and_then(|held| held.packed.clone())
                .filter(|packed| self.packs_the_same(packed, ops));
            let held = match (held, unchanged) {
                (Some(resident), Some(unchanged)) => {
                    self.use_inputs(&unchanged.inputs);
                    self.data.leaves.push(PlacedLeaf {
                        key,
                        resident,
                        packed: unchanged,
                    });
                    continue;
                }
                (held, _) => held,
            };
            let first = held.as_ref().map_or(space.end(), |held| held.blocks.start);
            let mut pieces = self.pack_leaf(plan, leaf, index, first)?;
            let blocks = self.data.leaf_range.end_block() - first;
            let resident = match held {
                Some(held) if blocks <= held.blocks.len() => held,
                outgrown => {
                    if let Some(outgrown) = outgrown {
                        space.release(outgrown.blocks);
                    }
                    let at = space.allocate(blocks);
                    if at != first {
                        pieces = self.pack_leaf(plan, leaf, index, at)?;
                    }
                    ResidentLeaf::unwritten(at..at + blocks)
                }
            };
            let packed = PackedLeaf {
                ops: ops.to_vec(),
                inputs: std::mem::take(&mut self.inputs),
                pieces,
                range: std::mem::take(&mut self.data.leaf_range),
            };
            self.data.leaves.push(PlacedLeaf {
                key,
                resident,
                packed: Arc::new(packed),
            });
        }
        Ok(())
    }

    fn packs_the_same(&mut self, packed: &PackedLeaf<Sampling>, ops: &[PrimitiveOp]) -> bool {
        packed.ops == ops && self.reads_the_same(&packed.inputs)
    }

    fn pack_leaf(
        &mut self,
        plan: &ExecutionPlan,
        leaf: &PlannedLeaf,
        index: usize,
        block: usize,
    ) -> Result<Vec<Vec<OpPiece<Sampling>>>, GpuDrawError> {
        self.target = RangeId::Leaf(index);
        self.inputs.clear();
        self.range().restart_leaf(block)?;
        let pieces = (plan.ops()[leaf.ops()].iter())
            .map(|op| self.op_pieces(op))
            .collect();
        self.target = RangeId::Frame;
        pieces
    }

    pub(super) fn leaf_headers(
        &mut self,
        leaves: &[PlacedLeaf<Sampling>],
    ) -> Result<Vec<Vec<PlacementRecord>>, GpuDrawError> {
        (leaves.iter())
            .map(|leaf| {
                (leaf.range().header.iter())
                    .map(|&placement| self.placement_record(placement))
                    .collect()
            })
            .collect()
    }

    pub(super) fn stage_leaves<Buffer: Clone>(
        &mut self,
        leaves: Vec<PlacedLeaf<Sampling>>,
        headers: Vec<Vec<PlacementRecord>>,
        space: &mut InstanceSpace<Sampling, Buffer>,
        progress: FramesInFlight,
    ) -> Result<(), GpuDrawError> {
        for (leaf, header) in leaves.into_iter().zip(headers) {
            let body_kept = leaf.keeps_the_held_packing();
            let PlacedLeaf {
                key,
                mut resident,
                packed,
            } = leaf;
            let at = resident.blocks.start * BLOCK_WORDS;
            let (staged, writes) = (&mut self.data.staged_bytes, &mut self.data.space_writes);
            if body_kept && resident.body_written_before(progress.first_unfinished()) {
                let moved = (header.iter().enumerate())
                    .filter(|(slot, record)| resident.header.get(*slot) != Some(record));
                for (slot, record) in moved {
                    let at = at + slot * words_of::<PlacementRecord>();
                    stage_words(
                        staged,
                        writes,
                        at,
                        record_words(std::slice::from_ref(record)),
                    )?;
                }
            } else {
                let header_words = (record_words(&header))
                    .chain(std::iter::repeat([0; 4]))
                    .take(BLOCK_WORDS);
                stage_words(staged, writes, at, header_words.chain(packed.range.body()))?;
                resident.wrote_body(body_kept, progress.drawing());
            }
            resident.header = header;
            resident.packed = Some(packed);
            space.hold_leaf(key, resident);
        }
        Ok(())
    }
}

fn record_words(records: &[PlacementRecord]) -> impl Iterator<Item = Words> {
    bytemuck::cast_slice(records).iter().copied()
}
