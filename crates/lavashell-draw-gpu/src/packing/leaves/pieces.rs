// SPDX-License-Identifier: GPL-3.0-only
use super::PackedLeaf;
use crate::frame_inputs::ExternalSamplingKey;
use crate::packing::geometry::OpPiece;
use crate::packing::{FrameData, RangeId};
use lavashell_draw::ExecutionPlan;
use std::ops::Range;
use std::sync::Arc;

pub(in crate::packing) struct LeafPiecesCursor<Sampling> {
    index: usize,
    ops: Range<usize>,
    packed: Arc<PackedLeaf<Sampling>>,
}

pub(in crate::packing) enum OpPieces<'pieces, Sampling> {
    Leaf {
        range: RangeId,
        pieces: &'pieces [OpPiece<Sampling>],
    },
    Frame(Vec<OpPiece<Sampling>>),
}

impl<Sampling: ExternalSamplingKey> LeafPiecesCursor<Sampling> {
    pub(in crate::packing) fn select<'cursor>(
        cursor: &'cursor mut Option<Self>,
        data: &FrameData<Sampling>,
        plan: &ExecutionPlan,
        op: usize,
    ) -> Option<OpPieces<'cursor, Sampling>> {
        if !cursor.as_ref().is_some_and(|held| held.ops.contains(&op)) {
            *cursor = Self::for_op(data, plan, op);
        }
        let held = cursor.as_ref()?;
        let pieces = held.packed.pieces.get(op - held.ops.start)?;
        Some(OpPieces::Leaf {
            range: RangeId::Leaf(held.index),
            pieces: pieces.as_slice(),
        })
    }

    fn for_op(data: &FrameData<Sampling>, plan: &ExecutionPlan, op: usize) -> Option<Self> {
        let leaves = plan.leaves();
        let index = leaves.partition_point(|leaf| leaf.ops().end <= op);
        let leaf = leaves.get(index).filter(|leaf| leaf.ops().contains(&op))?;
        let packed = Arc::clone(&data.leaves.get(index)?.packed);
        Some(Self {
            index,
            ops: leaf.ops(),
            packed,
        })
    }
}

impl<Sampling: ExternalSamplingKey> OpPieces<'_, Sampling> {
    pub(in crate::packing) const fn is_empty(&self) -> bool {
        match self {
            Self::Leaf { pieces, .. } => pieces.is_empty(),
            Self::Frame(pieces) => pieces.is_empty(),
        }
    }

    pub(in crate::packing) fn iter(&self) -> impl Iterator<Item = (RangeId, &OpPiece<Sampling>)> {
        let (pieces, override_range) = match self {
            Self::Leaf { range, pieces } => (*pieces, Some(*range)),
            Self::Frame(pieces) => (pieces.as_slice(), None),
        };
        pieces
            .iter()
            .map(move |piece| (override_range.unwrap_or(piece.range), piece))
    }

    pub(in crate::packing) fn into_owned_pieces(self) -> Vec<OpPiece<Sampling>> {
        match self {
            Self::Frame(pieces) => pieces,
            Self::Leaf { range, pieces } => pieces
                .iter()
                .map(|piece| OpPiece {
                    range,
                    ..piece.clone()
                })
                .collect(),
        }
    }

    pub(in crate::packing) fn with_patched_slice<T>(
        &self,
        use_slice: impl FnOnce(&[OpPiece<Sampling>]) -> T,
    ) -> T {
        match self {
            Self::Frame(pieces) => use_slice(pieces.as_slice()),
            Self::Leaf {
                range,
                pieces: [piece],
            } => use_slice(&[OpPiece {
                range: *range,
                ..piece.clone()
            }]),
            Self::Leaf { pieces: [], .. } => use_slice(&[]),
            Self::Leaf { range, pieces } => {
                let owned: Vec<_> = pieces
                    .iter()
                    .map(|piece| OpPiece {
                        range: *range,
                        ..piece.clone()
                    })
                    .collect();
                use_slice(&owned)
            }
        }
    }
}
