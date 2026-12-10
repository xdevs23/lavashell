// SPDX-License-Identifier: GPL-3.0-only
mod quads;

use super::axis_rrect::{
    AxisPackOutcome, AxisPieceDomain, AxisPlacementDependence, AxisRrectGeometry,
};
use super::needs::PieceNeeds;
use super::outlines::{ClipRegion, PackedClip};
use super::runs::{PieceSource, RunPiece};
use super::{Packing, RangeId, WorkingSpace, order_pieces, premultiplied_in};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{ImageTexture, PassClear, PassStart, Step};
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    AffineTransform, Brush, DeviceProgramRead, ExecutionPlan, GeometryPass, Paint, PixelRect,
    PrimitiveOp, PrimitivePaint, PrimitiveShape, ShapeId, TargetStart, UnitInterval,
};
use lavashell_draw_shaders::records::{InstanceRecord, Words};
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use lavashell_draw_shaders::{Coverage, ShaderFeature};
pub(super) use quads::{covered_hole, edge_quads, instance_quads, rect_area};
use std::ops::Range;

#[derive(Clone, Debug)]
pub(super) struct OpPiece<Sampling> {
    pub(super) range: RangeId,
    pub(super) bounds: PixelRect,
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
}

pub(super) struct InstanceTemplate<Sampling> {
    pub(super) record: InstanceRecord,
    pub(super) image: Option<ImageTexture<Sampling>>,
    pub(super) paint_needs: PieceNeeds,
    pub(super) needs: PieceNeeds,
}

pub(super) struct PackedPaint<Sampling> {
    pub(super) paint: [u32; 4],
    pub(super) color: [f32; 4],
    pub(super) from_local: AffineTransform,
    pub(super) image: Option<ImageTexture<Sampling>>,
    pub(super) needs: PieceNeeds,
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn geometry(
        &mut self,
        geometry: &GeometryPass,
        plan: &ExecutionPlan,
    ) -> Result<(), GpuDrawError> {
        let scissor = geometry.scissor();
        let Some(written) = scissor.pixel_range(self.extent) else {
            return Ok(());
        };
        let working_space = self.working_space;
        let cleared_to = |color| -> Result<PassClear, GpuDrawError> {
            Ok(PassClear {
                color: premultiplied_in(color, working_space)?,
                range: written.clone(),
            })
        };
        let start = match geometry.start() {
            Some(TargetStart::CopyOf(source)) => Some(PassStart::CopyOf {
                source: source.slot(),
                range: written.clone(),
            }),
            Some(TargetStart::FrameClear(color)) => {
                Some(self.root.start.frame_start(cleared_to(color)?))
            }
            Some(TargetStart::Clear(color)) => Some(PassStart::Clear(cleared_to(color)?)),
            None => None,
        };
        let mut pieces = std::mem::take(&mut self.data.pass_pieces);
        for batch in plan.batches_of(geometry) {
            let reads =
                (batch.bounds().intersect(scissor)).and_then(|read| read.pixel_range(self.extent));
            let batch_id = pieces.start_batch(batch.blend(), reads);
            for (index, op) in batch.ops().zip(plan.ops_of(batch)) {
                let op_pieces = match self.data.leaf_pieces(plan, index) {
                    Some(op_pieces) => op_pieces,
                    None => self.op_pieces(op)?,
                };
                if let PrimitivePaint::Program(call) = op.paint()
                    && let DeviceProgramRead::Destination { reach, blur } = call.read()
                {
                    let sight = self.sight_run(op, call, reach, blur, geometry, op_pieces)?;
                    if let Some(sight) = sight {
                        pieces.add_closed(sight);
                    }
                    continue;
                }
                let local_shape = self.op_axis_shape(op);
                for piece in op_pieces {
                    let placed = ClipRegion::with_axis_shape(piece.bounds, local_shape)
                        .placed_by(op.placement());
                    let drawn = placed.map(|region| region.quad);
                    let placement_needs = match placed {
                        Some(region) => self.clip_needs_within(op.placement().clip(), region)?,
                        None => PieceNeeds::default(),
                    };
                    pieces.add(
                        batch_id,
                        RunPiece {
                            coverage: piece.coverage,
                            source: piece_source(op.paint(), piece.mask, piece.image),
                            drawn,
                            range: piece.range,
                            instances: piece.instances,
                            needs: piece.needs.and(placement_needs).shader_features(),
                        },
                    );
                }
            }
        }
        let runs = pieces.plan_runs(
            self.extent,
            &written,
            self.dual_source,
            &mut self.routing,
            |pieces| order_pieces(&mut self.data.order, pieces),
        )?;
        self.data.pass_pieces = pieces;
        self.data.steps.push(Step::Geometry {
            target: geometry.target().slot(),
            start,
            runs,
        });
        Ok(())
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
            PrimitiveShape::Glyphs(glyphs) => return self.glyphs(glyphs, template, drawn),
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
        let Some(bounds) = quads.iter().copied().reduce(PixelRect::union) else {
            return Ok(None);
        };
        let instances = self.shape_instances(shape, record, quads)?;
        Ok(Some(OpPiece {
            range: self.target,
            bounds,
            coverage: Coverage::Shared,
            mask,
            image,
            instances,
            needs,
            axis_placement: AxisPlacementDependence::None,
        }))
    }

    fn packed_paint(&mut self, op: &PrimitiveOp) -> Result<PackedPaint<Sampling>, GpuDrawError> {
        let paint_from_local = op.paint_from_local();
        Ok(match op.paint() {
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Solid(color),
                ..
            }) => PackedPaint {
                paint: [BrushKind::Solid.code(), 0, 0, 0],
                color: premultiplied_in(*color, self.working_space)?,
                from_local: paint_from_local,
                image: None,
                needs: PieceNeeds::default(),
            },
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Gradient(spec),
                ..
            }) => {
                if let Some(ramp) = self.try_ramp_paint(spec, paint_from_local)? {
                    ramp
                } else if self.working_space == WorkingSpace::LinearSrgb {
                    return Err(GpuDrawError::MissingSrgbGradientRamp);
                } else {
                    PackedPaint {
                        paint: [BrushKind::Gradient.code(), self.gradient(spec)?, 0, 0],
                        color: [0.0; 4],
                        from_local: paint_from_local,
                        image: None,
                        needs: PieceNeeds::feature(ShaderFeature::Gradient),
                    }
                }
            }
            PrimitivePaint::Image(brush) => self.image(brush, paint_from_local)?,
            PrimitivePaint::Program(call) => PackedPaint {
                paint: [
                    BrushKind::Program.code(),
                    self.program_call(call.call(), paint_from_local)?,
                    0,
                    0,
                ],
                color: [0.0; 4],
                from_local: paint_from_local,
                image: None,
                needs: PieceNeeds::default(),
            },
        })
    }

    pub(super) fn instance_template(
        &mut self,
        op: &PrimitiveOp,
        clip: PackedClip,
    ) -> Result<InstanceTemplate<Sampling>, GpuDrawError> {
        let packed = self.packed_paint(op)?;
        let [m0, m1, m2, m3, m4, m5] = packed.from_local.matrix();
        let opacity = op.group_opacity().map_or(1.0, UnitInterval::get);
        let record = InstanceRecord {
            quad: [0.0; 4],
            clip_bounds: clip.bounds,
            color: packed.color,
            shape: [0; 4],
            clips: clip.words,
            paint: packed.paint,
            paint_x: narrow_to_f32([m0, m2, m4, opacity])?,
            paint_y: narrow_to_f32([m1, m3, m5, 0.0])?,
            placement: self.placement(op.placement())?,
        };
        Ok(InstanceTemplate {
            record,
            image: packed.image,
            paint_needs: packed.needs,
            needs: clip.needs.and(packed.needs),
        })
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
