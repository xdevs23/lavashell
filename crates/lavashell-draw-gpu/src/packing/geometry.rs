// SPDX-License-Identifier: GPL-3.0-only
use super::needs::PieceNeeds;
use super::outlines::PackedClip;
use super::runs::{PieceSource, RunPiece};
use super::{Packing, RangeId, order_pieces, premultiplied};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{ImageTexture, PassClear, PassStart, Step};
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    AffineTransform, Brush, DeviceProgramRead, ExecutionPlan, GeometryPass, Paint, PixelRect,
    PrimitiveOp, PrimitivePaint, PrimitiveShape, RoundedRectShape, ShadowInterior, ShapeId,
    TargetStart, UnitInterval,
};
use lavashell_draw_shaders::records::{InstanceRecord, Words};
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use lavashell_draw_shaders::{Coverage, ShaderFeature};
use std::f64::consts::FRAC_1_SQRT_2;
use std::ops::Range;

const INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS: f64 = 1.0 - FRAC_1_SQRT_2;

#[derive(Clone, Debug)]
pub(super) struct OpPiece<Sampling> {
    pub(super) range: RangeId,
    pub(super) bounds: PixelRect,
    pub(super) coverage: Coverage,
    pub(super) mask: Option<AtlasPage>,
    pub(super) image: Option<ImageTexture<Sampling>>,
    pub(super) instances: Range<u32>,
    pub(super) needs: PieceNeeds,
}

pub(super) struct InstanceTemplate<Sampling> {
    pub(super) record: InstanceRecord,
    pub(super) image: Option<ImageTexture<Sampling>>,
    pub(super) needs: PieceNeeds,
}

pub(super) struct PackedPaint<Sampling> {
    pub(super) paint: [u32; 4],
    pub(super) color: [f32; 4],
    pub(super) from_local: AffineTransform,
    pub(super) image: Option<ImageTexture<Sampling>>,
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
        let cleared_to = |color| -> Result<PassClear, GpuDrawError> {
            Ok(PassClear {
                color: premultiplied(color)?,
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
                let placement_needs = self.clip(op.placement().clip())?.needs;
                for piece in op_pieces {
                    pieces.add(
                        batch_id,
                        RunPiece {
                            coverage: piece.coverage,
                            source: piece_source(op.paint(), piece.mask, piece.image),
                            drawn: op.placement().visible(piece.bounds),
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

    pub(super) fn op_pieces(
        &mut self,
        op: &PrimitiveOp,
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let Some(quad) = op.visible_local_bounds().map(PixelRect::covered_pixels) else {
            return Ok(Vec::new());
        };
        let clip = self.clip_within(op.clip(), quad)?;
        let shape_hole = shape_hole_id(op.shape())
            .map(|id| self.outline(id))
            .transpose()?
            .and_then(|outline| outline.hole);
        let quads = instance_quads(quad, shape_hole, self.clip_cutout_holes(op.clip()));
        let Some(drawn) = quads.iter().copied().reduce(PixelRect::union) else {
            return Ok(Vec::new());
        };
        let template = self.instance_template(op, clip)?;
        let (shape, shape_needs) = match op.shape() {
            PrimitiveShape::Glyphs(glyphs) => return self.glyphs(glyphs, template, drawn),
            PrimitiveShape::RoundedRect(shape) => {
                let outline = self.outline(*shape)?;
                (outline.filled(), outline.fill_needs())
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
                let cut = match params.interior() {
                    ShadowInterior::Drawn => PieceNeeds::default(),
                    ShadowInterior::Cut => PieceNeeds::regions(ShaderFeature::Edges, 1),
                };
                (
                    [
                        ShapeKind::Shadow.code(),
                        self.outline(*caster)?.at,
                        self.shadow(params, *caster)?,
                        params.interior().code(),
                    ],
                    PieceNeeds::feature(ShaderFeature::Shadow).and(cut),
                )
            }
        };
        let instances = self.shape_instances(shape, template.record, &quads)?;
        Ok(vec![OpPiece {
            range: self.target,
            bounds: drawn,
            coverage: Coverage::Shared,
            mask: None,
            image: template.image,
            instances,
            needs: template.needs.and(shape_needs),
        }])
    }

    fn packed_paint(&mut self, op: &PrimitiveOp) -> Result<PackedPaint<Sampling>, GpuDrawError> {
        let paint_from_local = op.paint_from_local();
        Ok(match op.paint() {
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Solid(color),
                ..
            }) => PackedPaint {
                paint: [BrushKind::Solid.code(), 0, 0, 0],
                color: premultiplied(*color)?,
                from_local: paint_from_local,
                image: None,
            },
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Gradient(spec),
                ..
            }) => PackedPaint {
                paint: [BrushKind::Gradient.code(), self.gradient(spec)?, 0, 0],
                color: [0.0; 4],
                from_local: paint_from_local,
                image: None,
            },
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
        let painted = match op.paint() {
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Gradient(_),
                ..
            }) => PieceNeeds::feature(ShaderFeature::Gradient),
            PrimitivePaint::Brushed(_) | PrimitivePaint::Image(_) | PrimitivePaint::Program(_) => {
                PieceNeeds::default()
            }
        };
        Ok(InstanceTemplate {
            record,
            image: packed.image,
            needs: clip.needs.and(painted),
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

fn rect_area(rect: PixelRect) -> f64 {
    rect.width() * rect.height()
}

fn shape_hole_id(shape: &PrimitiveShape) -> Option<ShapeId> {
    match shape {
        PrimitiveShape::Band { inner, .. } => Some(*inner),
        PrimitiveShape::Shadow { caster, params } if params.interior() == ShadowInterior::Cut => {
            Some(*caster)
        }
        PrimitiveShape::RoundedRect(_)
        | PrimitiveShape::Field(_)
        | PrimitiveShape::Path(_)
        | PrimitiveShape::Shadow { .. }
        | PrimitiveShape::Glyphs(_) => None,
    }
}

fn instance_quads(
    quad: PixelRect,
    shape_hole: Option<PixelRect>,
    clip_holes: &[PixelRect],
) -> Vec<PixelRect> {
    let hole = (shape_hole.into_iter().chain(clip_holes.iter().copied()))
        .filter_map(|hole| hole.intersect(quad))
        .max_by(|a, b| rect_area(*a).total_cmp(&rect_area(*b)));
    match hole {
        Some(hole) => edge_quads(quad, hole),
        None => vec![quad],
    }
}

pub(super) fn covered_hole(inner: &RoundedRectShape) -> Option<PixelRect> {
    let [m0, m1, m2, m3, m4, m5] = inner.transform().matrix();
    if m1 != 0.0 || m2 != 0.0 {
        return None;
    }
    let rect = inner.rect();
    let radii = inner.radii().clockwise_from_top_left();
    let inset = |largest_radius: f64, scale: f64| {
        largest_radius * scale.abs() * INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS + 1.0
    };
    let reach_x = inset(
        radii.iter().map(|radius| radius.x()).fold(0.0, f64::max),
        m0,
    );
    let reach_y = inset(
        radii.iter().map(|radius| radius.y()).fold(0.0, f64::max),
        m3,
    );
    let [x0, x1] = [m0 * rect.min_x() + m4, m0 * rect.max_x() + m4];
    let [y0, y1] = [m3 * rect.min_y() + m5, m3 * rect.max_y() + m5];
    let hole = PixelRect::from_edges(
        x0.min(x1) + reach_x,
        y0.min(y1) + reach_y,
        x0.max(x1) - reach_x,
        y0.max(y1) - reach_y,
    );
    Some(hole.ok()?.covered_pixels())
}

fn edge_quads(quad: PixelRect, hole: PixelRect) -> Vec<PixelRect> {
    let (left, right) = ([quad.min_x(), hole.min_x()], [hole.max_x(), quad.max_x()]);
    let (above, below) = ([quad.min_y(), hole.min_y()], [hole.max_y(), quad.max_y()]);
    let (across, beside) = ([quad.min_x(), quad.max_x()], [hole.min_y(), hole.max_y()]);
    [
        (across, above),
        (across, below),
        (left, beside),
        (right, beside),
    ]
    .into_iter()
    .filter_map(|([min_x, max_x], [min_y, max_y])| {
        PixelRect::from_edges(min_x, min_y, max_x, max_y).ok()
    })
    .filter(|edge| !edge.is_empty())
    .collect()
}

#[cfg(test)]
mod tests;
