// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, RangeId, premultiplied};
use crate::blend_route::{Coverage, DualSourceBlending};
use crate::glyph_pages::AtlasPage;
use crate::programs::{Brushing, ExternalBrushing};
use crate::records::{InstanceRecord, Words, floats, rect_edges};
use crate::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use crate::steps::{
    DrawRun, GeometryRun, ImageTexture, PassClear, PassStart, RootStart, Shading, Step,
};
use lavashell_draw::{
    AffineTransform, BlendMode, Brush, DrawError, ExecutionPlan, GeometryPass, Paint, PixelRange,
    PixelRect, PrimitiveOp, PrimitivePaint, PrimitiveShape, RoundedRectShape, ShapeId, TargetStart,
    UnitInterval, WorkingTargetId,
};
use std::f64::consts::FRAC_1_SQRT_2;
use std::ops::Range;

const INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS: f64 = 1.0 - FRAC_1_SQRT_2;

#[derive(Clone, Debug)]
pub(super) struct OpPiece {
    pub(super) range: RangeId,
    pub(super) coverage: Coverage,
    pub(super) mask: Option<AtlasPage>,
    pub(super) image: Option<ImageTexture>,
    pub(super) instances: Range<u32>,
}

pub(super) struct PackedPaint {
    pub(super) paint: [u32; 4],
    pub(super) color: [f32; 4],
    pub(super) from_local: AffineTransform,
    pub(super) image: Option<ImageTexture>,
}

impl Packing<'_> {
    pub(super) fn geometry(
        &mut self,
        geometry: &GeometryPass,
        plan: &ExecutionPlan,
    ) -> Result<(), DrawError> {
        let scissor = geometry.scissor();
        let Some(written) = scissor.pixel_range(self.extent) else {
            return Ok(());
        };
        let start = match geometry.start() {
            Some(TargetStart::CopyOf(source)) => Some(PassStart::CopyOf {
                source: source.slot(),
                range: written.clone(),
            }),
            Some(TargetStart::Clear(color)) => {
                let clear = PassClear {
                    color: premultiplied(color)?,
                    range: written.clone(),
                };
                let over_host_pixels = geometry.target() == WorkingTargetId::ROOT
                    && self.root.start == RootStart::HostPixels;
                Some(if over_host_pixels {
                    PassStart::OverHostPixels(clear)
                } else {
                    PassStart::Clear(clear)
                })
            }
            None => None,
        };
        let mut runs = Vec::new();
        for batch in plan.batches_of(geometry) {
            let mut batch_runs = BatchRuns {
                first_of_batch: runs.len(),
                runs: &mut runs,
                mode: batch.blend(),
                reads: (batch.bounds().intersect(scissor))
                    .and_then(|read| read.pixel_range(self.extent)),
                scissor: written.clone(),
                dual_source: self.pipelines.dual_source,
            };
            for (index, op) in batch.ops().zip(plan.ops_of(batch)) {
                let pieces = match self.data.leaf_pieces(plan, index) {
                    Some(pieces) => pieces,
                    None => self.op_pieces(op)?,
                };
                if let PrimitivePaint::Program(call) = op.paint() {
                    if let Some(program) = self.program_run(op, call, geometry, pieces)? {
                        batch_runs.runs.push(program);
                    }
                } else {
                    for piece in pieces {
                        let instances = self.order(piece.range, piece.instances)?;
                        batch_runs.add(piece.coverage, piece.mask, piece.image, instances);
                    }
                }
            }
        }
        self.data.steps.push(Step::Geometry {
            target: geometry.target().slot(),
            start,
            runs,
        });
        Ok(())
    }

    pub(super) fn op_pieces(&mut self, op: &PrimitiveOp) -> Result<Vec<OpPiece>, DrawError> {
        let quads = instance_quads(op, |inner| self.shape(inner));
        let Some(drawn) = quads.iter().copied().reduce(PixelRect::union) else {
            return Ok(Vec::new());
        };
        let (template, image) = self.instance_template(op)?;
        let shape = match op.shape() {
            PrimitiveShape::Glyphs(glyphs) => return self.glyphs(glyphs, template, drawn, image),
            PrimitiveShape::RoundedRect(shape) => {
                [ShapeKind::RoundedRect.code(), self.outline(*shape)?, 0, 0]
            }
            PrimitiveShape::Band { outer, inner } => [
                ShapeKind::Band.code(),
                self.outline(*outer)?,
                self.outline(*inner)?,
                0,
            ],
            PrimitiveShape::Path(path) => [
                ShapeKind::Path.code(),
                self.path(path)?,
                path.rule().code(),
                0,
            ],
            PrimitiveShape::Shadow { caster, params } => [
                ShapeKind::Shadow.code(),
                self.outline(*caster)?,
                self.shadow(params, *caster)?,
                params.interior().code(),
            ],
        };
        let instances = self.shape_instances(shape, template, &quads)?;
        Ok(vec![OpPiece {
            range: self.target,
            coverage: Coverage::Shared,
            mask: None,
            image,
            instances,
        }])
    }

    fn packed_paint(&mut self, op: &PrimitiveOp) -> Result<PackedPaint, DrawError> {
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
    ) -> Result<(InstanceRecord, Option<ImageTexture>), DrawError> {
        let packed = self.packed_paint(op)?;
        let [m0, m1, m2, m3, m4, m5] = packed.from_local.matrix();
        let opacity = op.group_opacity().map_or(1.0, UnitInterval::get);
        let (clips, clip_bounds) = self.clip(op.clip())?;
        let template = InstanceRecord {
            quad: [0.0; 4],
            clip_bounds,
            color: packed.color,
            shape: [0; 4],
            clips,
            paint: packed.paint,
            paint_x: floats([m0, m2, m4, opacity])?,
            paint_y: floats([m1, m3, m5, 0.0])?,
            placement: self.placement(op.placement())?,
        };
        Ok((template, packed.image))
    }

    fn shape_instances(
        &mut self,
        shape: Words,
        template: InstanceRecord,
        quads: &[PixelRect],
    ) -> Result<Range<u32>, DrawError> {
        let records = (quads.iter())
            .map(|quad| {
                Ok(InstanceRecord {
                    quad: floats(rect_edges(*quad))?,
                    shape,
                    ..template
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        Ok(self.pack_instances(records)?)
    }
}

pub(super) struct BatchRuns<'runs> {
    runs: &'runs mut Vec<GeometryRun>,
    first_of_batch: usize,
    mode: BlendMode,
    reads: Option<PixelRange>,
    scissor: PixelRange,
    dual_source: DualSourceBlending,
}

impl BatchRuns<'_> {
    pub(super) fn add(
        &mut self,
        coverage: Coverage,
        mask: Option<AtlasPage>,
        image: Option<ImageTexture>,
        instances: Range<u32>,
    ) {
        if instances.is_empty() {
            return;
        }
        let shading = match (mask, &image) {
            (None, None) => Shading::Built(Brushing::Shape),
            (Some(_), None) => Shading::Built(Brushing::Glyph),
            (None, Some(ImageTexture::Uploaded(_))) => Shading::Built(Brushing::Image),
            (Some(_), Some(ImageTexture::Uploaded(_))) => Shading::Built(Brushing::GlyphImage),
            (None, Some(ImageTexture::External { sampling, .. })) => {
                Shading::External(ExternalBrushing::Image, *sampling)
            }
            (Some(_), Some(ImageTexture::External { sampling, .. })) => {
                Shading::External(ExternalBrushing::GlyphImage, *sampling)
            }
        };
        let route = self.dual_source.route(self.mode, coverage);
        let last_of_this_batch = self.runs.len() > self.first_of_batch;
        match self.runs.last_mut() {
            Some(GeometryRun::Draw(last))
                if (last.route, last.mask, &last.image) == (route, mask, &image)
                    && (last_of_this_batch || !route.reads_destination()) =>
            {
                last.instances.end = instances.end;
            }
            Some(_) | None => self.runs.push(GeometryRun::Draw(DrawRun {
                shading,
                mode: self.mode,
                route,
                instances,
                reads: self.reads.clone().filter(|_| route.reads_destination()),
                scissor: self.scissor.clone(),
                mask,
                image,
            })),
        }
    }
}

fn instance_quads(
    op: &PrimitiveOp,
    shape: impl FnOnce(ShapeId) -> RoundedRectShape,
) -> Vec<PixelRect> {
    let Some(quad) = op.visible_local_bounds().map(PixelRect::covered_pixels) else {
        return Vec::new();
    };
    let hole = match op.shape() {
        PrimitiveShape::Band { inner, .. } => covered_hole(&shape(*inner)),
        PrimitiveShape::RoundedRect(_)
        | PrimitiveShape::Path(_)
        | PrimitiveShape::Shadow { .. }
        | PrimitiveShape::Glyphs(_) => None,
    };
    match hole.and_then(|hole| hole.intersect(quad)) {
        Some(hole) => edge_quads(quad, hole),
        None => vec![quad],
    }
}

fn covered_hole(inner: &RoundedRectShape) -> Option<PixelRect> {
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
