// SPDX-License-Identifier: GPL-3.0-only
mod clustered;
mod overwrite;
mod paint;
mod quads;

use super::axis_rrect::{
    AxisPackOutcome, AxisPieceDomain, AxisPlacementDependence, AxisRrectGeometry,
};
use super::drawn_quads::DrawnQuads;
use super::layers::BackdropFold;
use super::leaves::LeafPiecesCursor;
use super::needs::PieceNeeds;
use super::outlines::{ClipRegion, PackedClip};
use super::runs::{PieceSource, RunPiece};
use super::{Packing, RangeId, premultiplied_in};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{GeometryRun, ImageTexture, PassClear, PassStart, Step};
use crate::word_space::{narrow_to_f32, rect_edges};
use clustered::PassPieceCollector;
use lavashell_draw::{
    BlendMode, DeviceProgramRead, ExecutionPlan, GeometryPass, PixelRange, PixelRect, PrimitiveOp,
    PrimitivePaint, PrimitiveShape, ShapeId, TargetStart, TimingLabel,
};
use lavashell_draw_shaders::records::{InstanceRecord, Words};
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use lavashell_draw_shaders::{Coverage, ShaderFeature};
pub(super) use paint::{InstanceTemplate, PackedPaint};
pub(super) use quads::{
    INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS, covered_hole, edge_quads, instance_quads, quads_bounds,
    quads_bounds_f32, rect_area,
};
use std::ops::Range;

#[derive(Clone, Debug)]
pub(super) struct OpPiece<Sampling> {
    pub(super) range: RangeId,
    pub(super) drawn: DrawnQuads,
    pub(super) coverage: Coverage,
    pub(super) mask: Option<AtlasPage>,
    pub(super) image: Option<ImageTexture<Sampling>>,
    pub(super) instances: Range<u32>,
    pub(super) needs: PieceNeeds,
    pub(super) axis_placement: AxisPlacementDependence,
}

impl<Sampling> OpPiece<Sampling> {
    pub(super) const fn with_axis_placement(
        mut self,
        axis_placement: AxisPlacementDependence,
    ) -> Self {
        self.axis_placement = axis_placement;
        self
    }

    pub(super) const fn axis_shape(&self) -> Option<AxisRrectGeometry> {
        match self.axis_placement {
            AxisPlacementDependence::RequiresBoxPlacementClip(region)
            | AxisPlacementDependence::BlockedByCurvedPlacementClip(region)
            | AxisPlacementDependence::PromotedPlacementClip(region) => region.axis_shape,
            AxisPlacementDependence::None => None,
        }
    }
}

enum OpPieces<'pieces, Sampling> {
    Leaf {
        range: RangeId,
        pieces: &'pieces [OpPiece<Sampling>],
    },
    Frame(Vec<OpPiece<Sampling>>),
}

impl<Sampling> OpPieces<'_, Sampling> {
    const fn is_empty(&self) -> bool {
        match self {
            Self::Leaf { pieces, .. } => pieces.is_empty(),
            Self::Frame(pieces) => pieces.is_empty(),
        }
    }
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    fn geometry_pass_start(
        &self,
        start: Option<TargetStart>,
        written: &lavashell_draw::PixelRange,
    ) -> Result<Option<PassStart>, GpuDrawError> {
        let cleared_to = |color| -> Result<PassClear, GpuDrawError> {
            Ok(PassClear {
                color: premultiplied_in(color, self.working_space)?,
                range: written.clone(),
            })
        };
        Ok(match start {
            Some(TargetStart::CopyOf(source)) => Some(PassStart::CopyOf {
                source: source.slot(),
                range: written.clone(),
            }),
            Some(TargetStart::FrameClear(color)) => {
                Some(self.root.start.frame_start(cleared_to(color)?))
            }
            Some(TargetStart::Clear(color)) => Some(PassStart::Clear(cleared_to(color)?)),
            None => None,
        })
    }

    pub(super) fn geometry(
        &mut self,
        geometry: &GeometryPass,
        timed: &[TimingLabel],
        plan: &ExecutionPlan,
    ) -> Result<(), GpuDrawError> {
        let scissor = geometry.scissor();
        let Some(written) = scissor.pixel_range(self.extent) else {
            return Ok(());
        };
        let start = self.geometry_pass_start(geometry.start(), &written)?;
        let target = geometry.target().slot();
        let backdrop_regions = start
            .is_none()
            .then(|| self.folding_backdrop_regions(target, timed))
            .flatten();
        let mut overwrite_clear = match &start {
            Some(PassStart::Clear(clear)) => Some(clear.range.clone()),
            _ => None,
        };
        let mut collector = PassPieceCollector::for_pass(self, backdrop_regions);
        let mut current_leaf: Option<LeafPiecesCursor<Sampling>> = None;
        for batch in plan.batches_of(geometry) {
            let reads =
                (batch.bounds().intersect(scissor)).and_then(|read| read.pixel_range(self.extent));
            let mut sink = collector.start_batch(batch.blend(), reads);
            for (index, op) in batch.ops().zip(plan.ops_of(batch)) {
                if let PrimitivePaint::Program(call) = op.paint()
                    && let DeviceProgramRead::Destination { reach, blur } = call.read()
                {
                    let op_pieces = match self.data.leaf_pieces(plan, index) {
                        Some(op_pieces) => op_pieces,
                        None => self.op_pieces(op)?,
                    };
                    let sight = self.sight_run(op, call, reach, blur, geometry, op_pieces)?;
                    if let Some(sight) = sight {
                        overwrite_clear = None;
                        sink.add_closed(self, &written, sight)?;
                    }
                    continue;
                }
                let op_pieces =
                    match LeafPiecesCursor::pieces_for(&mut current_leaf, self.data, plan, index) {
                        Some((range, pieces)) => OpPieces::Leaf { range, pieces },
                        None => OpPieces::Frame(self.op_pieces(op)?),
                    };
                if op_pieces.is_empty() {
                    continue;
                }
                if let Some(clear_range) = overwrite_clear.take()
                    && let Some(run) = self.try_overwrite_clear_op_pieces(
                        op,
                        batch.blend(),
                        &clear_range,
                        &written,
                        &op_pieces,
                    )?
                {
                    sink.add_closed(self, &written, run)?;
                    continue;
                }
                let local_shape = self.op_axis_shape(op);
                let (pieces, leaf_range) = match &op_pieces {
                    OpPieces::Leaf { range, pieces } => (*pieces, Some(*range)),
                    OpPieces::Frame(pieces) => (pieces.as_slice(), None),
                };
                for piece in pieces {
                    let drawn = piece.drawn.placed_by(op.placement());
                    let placement_needs =
                        self.piece_placement_needs(op, piece, &drawn, local_shape)?;
                    sink.add_piece(
                        RunPiece {
                            coverage: piece.coverage,
                            source: piece_source(op.paint(), piece.mask, piece.image.clone()),
                            drawn,
                            range: leaf_range.unwrap_or(piece.range),
                            instances: piece.instances.clone(),
                            needs: piece.needs.and(placement_needs).shader_features(),
                        },
                        self.extent,
                        &written,
                    );
                }
            }
        }
        let runs = collector.finish(self, &written)?;
        let runs = if start.is_none() {
            match self.try_fold_into_backdrop(target, timed, runs) {
                BackdropFold::Folded => return Ok(()),
                BackdropFold::Separate(runs) => runs,
            }
        } else {
            runs
        };
        self.data.steps.push(Step::Geometry {
            target,
            start,
            runs,
        });
        Ok(())
    }

    fn try_overwrite_clear_op_pieces(
        &mut self,
        op: &PrimitiveOp,
        blend: BlendMode,
        clear_range: &PixelRange,
        written: &PixelRange,
        op_pieces: &OpPieces<'_, Sampling>,
    ) -> Result<Option<GeometryRun<Sampling>>, GpuDrawError> {
        let single_leaf_piece;
        let slice = match op_pieces {
            OpPieces::Frame(pieces) => pieces.as_slice(),
            OpPieces::Leaf {
                range,
                pieces: [piece],
            } => {
                single_leaf_piece = [OpPiece {
                    range: *range,
                    ..piece.clone()
                }];
                &single_leaf_piece
            }
            OpPieces::Leaf { .. } => return Ok(None),
        };
        self.try_overwrite_clear_run(op, blend, clear_range, written, slice)
    }

    fn piece_placement_needs(
        &mut self,
        op: &PrimitiveOp,
        piece: &OpPiece<Sampling>,
        drawn: &DrawnQuads,
        local_shape: Option<AxisRrectGeometry>,
    ) -> Result<PieceNeeds, GpuDrawError> {
        let (Some(quad), Some(placement_clip)) = (drawn.bounds(), op.placement().clip()) else {
            return Ok(PieceNeeds::default());
        };
        let axis_shape = piece
            .axis_shape()
            .or(local_shape)
            .and_then(|shape| shape.translated(op.placement().offset().map(f64::from)));
        let coarse = self.clip_needs_within(
            Some(placement_clip),
            ClipRegion::with_axis_shape(quad, axis_shape),
        )?;
        if coarse == PieceNeeds::default() || axis_shape.is_some() || drawn.as_slice().len() <= 1 {
            return Ok(coarse);
        }
        let mut refined = PieceNeeds::default();
        for &rect in drawn.as_slice() {
            refined =
                refined.and(self.clip_needs_within(Some(placement_clip), ClipRegion::rect(rect))?);
        }
        Ok(refined)
    }

    fn op_axis_shape(&mut self, op: &PrimitiveOp) -> Option<AxisRrectGeometry> {
        match op.shape() {
            PrimitiveShape::RoundedRect(id) => AxisRrectGeometry::of(&self.shape(*id)),
            PrimitiveShape::Band { outer, .. } => AxisRrectGeometry::of(&self.shape(*outer)),
            PrimitiveShape::Field(..)
            | PrimitiveShape::Path(..)
            | PrimitiveShape::Shadow { .. }
            | PrimitiveShape::Glyphs(..) => None,
        }
    }

    pub(super) fn op_pieces(
        &mut self,
        op: &PrimitiveOp,
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let Some(quad) = op.visible_local_bounds().map(PixelRect::covered_pixels) else {
            return Ok(Vec::new());
        };
        if let PrimitiveShape::Shadow { caster, params } = op.shape()
            && let Some(pieces) = self.try_cut_shadow_pieces(op, *caster, params, quad)?
        {
            return Ok(pieces);
        }
        let drawn_shape = self.op_axis_shape(op);
        let clip = self.clip_within(op.clip(), ClipRegion::with_axis_shape(quad, drawn_shape))?;
        let clip_holes = self.clip_cutout_holes(op.clip()).to_vec();
        let axis_outcome = match op.shape() {
            PrimitiveShape::Path(path) => {
                if let Some(pieces) =
                    self.try_cached_path_pieces(op, path, quad, clip, &clip_holes)?
                {
                    return Ok(pieces);
                }
                AxisPackOutcome::Ineligible
            }
            _ => self.try_axis_shape_pieces(
                op,
                AxisPieceDomain {
                    quad,
                    clip,
                    clip_holes: &clip_holes,
                },
            )?,
        };
        let fallback_dependence = match axis_outcome {
            AxisPackOutcome::Packed(pieces) => return Ok(pieces),
            AxisPackOutcome::BlockedByCurvedClips(region) => {
                AxisPlacementDependence::BlockedByCurvedPlacementClip(region)
            }
            AxisPackOutcome::Ineligible => AxisPlacementDependence::None,
        };
        if let PrimitiveShape::RoundedRect(shape) = op.shape()
            && clip_holes.is_empty()
            && !matches!(op.paint(), PrimitivePaint::Program(_))
        {
            return Ok(self
                .rounded_rect_pieces(op, *shape, quad, clip, drawn_shape)?
                .into_iter()
                .map(|piece| piece.with_axis_placement(fallback_dependence))
                .collect());
        }
        self.pack_general_op_pieces(op, quad, clip, &clip_holes, fallback_dependence)
    }

    fn pack_general_op_pieces(
        &mut self,
        op: &PrimitiveOp,
        quad: PixelRect,
        clip: PackedClip,
        clip_holes: &[PixelRect],
        fallback_dependence: AxisPlacementDependence,
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let shape_hole = shape_hole_id(op.shape())
            .map(|id| self.outline(id))
            .transpose()?
            .and_then(|outline| outline.hole);
        let quads = instance_quads(quad, shape_hole, clip_holes);
        let Some(drawn) = quads.iter().copied().reduce(PixelRect::union) else {
            return Ok(Vec::new());
        };
        let template = self.instance_template(op, clip)?;
        let (shape, shape_needs) = match op.shape() {
            PrimitiveShape::Glyphs(glyphs) => {
                let clip_with_needs = op.clip().filter(|_| clip.needs != PieceNeeds::default());
                return self.glyphs(clip_with_needs, glyphs, template, drawn);
            }
            PrimitiveShape::RoundedRect(shape) => {
                let outline = self.outline(*shape)?;
                (outline.filled_within(&quads)?, outline.fill_needs())
            }
            PrimitiveShape::Band { outer, inner } => (
                [
                    ShapeKind::Band.code(),
                    self.outline(*outer)?.at,
                    self.outline(*inner)?.at,
                    0,
                ],
                PieceNeeds::regions(ShaderFeature::Edges, 2),
            ),
            PrimitiveShape::Field(field) => {
                let packed = self.field(field, drawn)?;
                ([ShapeKind::Field.code(), packed.at, 0, 0], packed.needs)
            }
            PrimitiveShape::Path(path) => (
                [
                    ShapeKind::Path.code(),
                    self.path(path)?,
                    path.rule().code(),
                    0,
                ],
                PieceNeeds::regions(ShaderFeature::Paths, 1),
            ),
            PrimitiveShape::Shadow { caster, params } => {
                return Ok(self
                    .drawn_shadow_piece(op, *caster, params, template, &quads)?
                    .into_iter()
                    .collect());
            }
        };
        Ok(self
            .shape_piece(
                shape,
                template.record,
                None,
                template.image,
                &quads,
                template.needs.and(shape_needs),
            )?
            .map(|piece| piece.with_axis_placement(fallback_dependence))
            .into_iter()
            .collect())
    }

    fn rounded_rect_pieces(
        &mut self,
        op: &PrimitiveOp,
        shape: ShapeId,
        quad: PixelRect,
        clip: PackedClip,
        drawn_shape: Option<AxisRrectGeometry>,
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let outline = self.outline(shape)?;
        let interior = (outline.is_rounded())
            .then(|| outline.interior_pixels(quad))
            .transpose()?
            .flatten();
        let interior_clip = interior
            .map(|rect| self.clip_if_edge_free(op.clip(), rect))
            .transpose()?
            .flatten();
        let (Some(interior), Some(interior_clip)) = (interior, interior_clip) else {
            let template = self.instance_template(op, clip)?;
            let needs = template.needs.and(outline.fill_needs());
            return Ok(self
                .shape_piece(
                    outline.filled_within(&[quad])?,
                    template.record,
                    None,
                    template.image,
                    &[quad],
                    needs,
                )?
                .into_iter()
                .collect());
        };
        let template = self.instance_template(op, clip)?;
        let paint = template.paint_needs;
        let mut pieces = Vec::with_capacity(2);
        let interior_record = record_with_clip(template.record, interior_clip);
        if let Some(piece) = self.shape_piece(
            outline.rect_shape_words_within(&[interior])?,
            interior_record,
            None,
            template.image.clone(),
            &[interior],
            paint,
        )? {
            pieces.push(piece);
        }
        let rim_quads = edge_quads(quad, interior);
        if let Some(rim_bounds) = rim_quads.iter().copied().reduce(PixelRect::union) {
            let rim_clip = self.clip_within(
                op.clip(),
                ClipRegion::with_axis_shape(rim_bounds, drawn_shape),
            )?;
            let rim_record = record_with_clip(template.record, rim_clip);
            let rim_needs = rim_clip.needs.and(paint).and(outline.fill_needs());
            if let Some(piece) = self.shape_piece(
                outline.filled_within(&rim_quads)?,
                rim_record,
                None,
                template.image,
                &rim_quads,
                rim_needs,
            )? {
                pieces.push(piece);
            }
        }
        Ok(pieces)
    }

    pub(super) fn shape_piece(
        &mut self,
        shape: Words,
        record: InstanceRecord,
        mask: Option<AtlasPage>,
        image: Option<ImageTexture<Sampling>>,
        quads: &[PixelRect],
        needs: PieceNeeds,
    ) -> Result<Option<OpPiece<Sampling>>, GpuDrawError> {
        let drawn = DrawnQuads::from_slice(quads);
        if drawn.bounds().is_none() {
            return Ok(None);
        }
        let instances = self.shape_instances(shape, record, quads)?;
        Ok(Some(OpPiece {
            range: self.target,
            drawn,
            coverage: Coverage::Shared,
            mask,
            image,
            instances,
            needs,
            axis_placement: AxisPlacementDependence::None,
        }))
    }

    fn shape_instances(
        &mut self,
        shape: Words,
        template: InstanceRecord,
        quads: &[PixelRect],
    ) -> Result<Range<u32>, GpuDrawError> {
        let records = (quads.iter())
            .map(|quad| {
                Ok(InstanceRecord {
                    quad: narrow_to_f32(rect_edges(*quad))?,
                    shape,
                    ..template
                })
            })
            .collect::<Result<Vec<_>, GpuDrawError>>()?;
        self.pack_instances(records)
    }
}

pub(super) fn record_with_clip(record: InstanceRecord, clip: PackedClip) -> InstanceRecord {
    InstanceRecord {
        clips: clip.words,
        clip_bounds: clip.bounds,
        ..record
    }
}

fn piece_source<Sampling>(
    paint: &PrimitivePaint,
    mask: Option<AtlasPage>,
    image: Option<ImageTexture<Sampling>>,
) -> PieceSource<Sampling> {
    match paint {
        PrimitivePaint::Program(call) => PieceSource::Program(call.call().program()),
        PrimitivePaint::Brushed(_) | PrimitivePaint::Image(_) => {
            PieceSource::Brushed { mask, image }
        }
    }
}

fn shape_hole_id(shape: &PrimitiveShape) -> Option<ShapeId> {
    match shape {
        PrimitiveShape::Band { inner, .. } => Some(*inner),
        PrimitiveShape::RoundedRect(_)
        | PrimitiveShape::Field(_)
        | PrimitiveShape::Path(_)
        | PrimitiveShape::Shadow { .. }
        | PrimitiveShape::Glyphs(_) => None,
    }
}

#[cfg(test)]
mod tests;
