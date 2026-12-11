// SPDX-License-Identifier: GPL-3.0-only
mod classify;

use super::{AxisPackOutcome, AxisPieceDomain, AxisRrectGeometry, Containment};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::packing::Packing;
use crate::packing::needs::PieceNeeds;
use crate::packing::outlines::ClipRegion;
use lavashell_draw::{ClipStack, PrimitiveOp, PrimitiveShape, ShapeId};

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn try_clipped_axis_shape_pieces(
        &mut self,
        op: &PrimitiveOp,
        domain: AxisPieceDomain<'_>,
    ) -> Result<AxisPackOutcome<Sampling>, GpuDrawError> {
        let Some(clip_stack) = op.clip() else {
            return Ok(AxisPackOutcome::Ineligible);
        };
        if !domain.clip_holes.is_empty() || !self.clips_of(clip_stack).is_empty() {
            return Ok(AxisPackOutcome::Ineligible);
        }
        match op.shape() {
            PrimitiveShape::RoundedRect(shape_id) => {
                match self.try_promoted_sharp_rect(op, *shape_id, clip_stack, domain)? {
                    AxisPackOutcome::Ineligible => {
                        self.try_classified_clipped_rrect(op, *shape_id, clip_stack, domain)
                    }
                    outcome => Ok(outcome),
                }
            }
            PrimitiveShape::Band { outer, inner } => {
                match self.try_promoted_band(op, *outer, *inner, clip_stack, domain)? {
                    AxisPackOutcome::Ineligible => {
                        self.try_classified_clipped_band(op, *outer, *inner, clip_stack, domain)
                    }
                    outcome => Ok(outcome),
                }
            }
            _ => Ok(AxisPackOutcome::Ineligible),
        }
    }

    fn try_promoted_sharp_rect(
        &mut self,
        op: &PrimitiveOp,
        shape_id: ShapeId,
        clip_stack: ClipStack,
        domain: AxisPieceDomain<'_>,
    ) -> Result<AxisPackOutcome<Sampling>, GpuDrawError> {
        let shape = self.shape(shape_id);
        if !shape.equals_its_bounds() {
            return Ok(AxisPackOutcome::Ineligible);
        }
        let Some(rect_geometry) = AxisRrectGeometry::of(&shape) else {
            return Ok(AxisPackOutcome::Ineligible);
        };
        for clip_id in clip_stack.shape_ids() {
            let clip_shape = self.shape(clip_id);
            let Some(clip_geometry) = AxisRrectGeometry::of(&clip_shape) else {
                continue;
            };
            if rect_geometry.contains_strict(&clip_geometry)? != Containment::Enclosed {
                continue;
            }
            let promoted_clip = self.clip_within(
                Some(clip_stack),
                ClipRegion::axis_rrect(domain.quad, clip_geometry),
            )?;
            if promoted_clip.needs == PieceNeeds::default() {
                return self.try_axis_rounded_rect_pieces(
                    op,
                    clip_id,
                    AxisPieceDomain {
                        clip: promoted_clip,
                        ..domain
                    },
                );
            }
        }
        Ok(AxisPackOutcome::Ineligible)
    }

    fn try_promoted_band(
        &mut self,
        op: &PrimitiveOp,
        outer_id: ShapeId,
        inner_id: ShapeId,
        clip_stack: ClipStack,
        domain: AxisPieceDomain<'_>,
    ) -> Result<AxisPackOutcome<Sampling>, GpuDrawError> {
        let outer = self.shape(outer_id);
        let inner = self.shape(inner_id);
        let (Some(outer_geometry), Some(inner_geometry)) =
            (AxisRrectGeometry::of(&outer), AxisRrectGeometry::of(&inner))
        else {
            return Ok(AxisPackOutcome::Ineligible);
        };
        for clip_id in clip_stack.shape_ids() {
            let clip_shape = self.shape(clip_id);
            let Some(clip_geometry) = AxisRrectGeometry::of(&clip_shape) else {
                continue;
            };
            if outer_geometry.contains_strict(&clip_geometry)? != Containment::Enclosed
                || clip_geometry.contains_strict(&inner_geometry)? != Containment::Enclosed
            {
                continue;
            }
            let promoted_clip = self.clip_within(
                Some(clip_stack),
                ClipRegion::axis_rrect(domain.quad, clip_geometry),
            )?;
            if promoted_clip.needs == PieceNeeds::default() {
                return self.try_axis_band_pieces(
                    op,
                    clip_id,
                    inner_id,
                    AxisPieceDomain {
                        clip: promoted_clip,
                        ..domain
                    },
                );
            }
        }
        Ok(AxisPackOutcome::Ineligible)
    }
}
