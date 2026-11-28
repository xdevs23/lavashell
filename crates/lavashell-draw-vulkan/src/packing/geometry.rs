// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, premultiplied, range_edges};
use crate::programs::Brushing;
use crate::records::{InstanceRecord, floats};
use crate::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use crate::steps::{DrawRun, PassClear, Step};
use lavashell_draw::{
    Brush, DrawError, ExecutionPlan, GeometryPass, PixelExtent, PixelRange, PixelRect, PrimitiveOp,
    PrimitiveShape, RoundedRectShape, ShapeArena, UnitInterval,
};
use std::ops::Range;

impl Packing<'_> {
    pub(super) fn geometry(
        &mut self,
        geometry: &GeometryPass,
        plan: &ExecutionPlan,
    ) -> Result<(), DrawError> {
        let scissor = geometry.scissor();
        let clear = match (geometry.clear(), scissor.pixel_range(self.extent)) {
            (Some(color), Some(range)) => Some(PassClear {
                color: premultiplied(color)?,
                range,
            }),
            (Some(_), None) | (None, _) => None,
        };
        let mut runs: Vec<DrawRun> = Vec::new();
        for batch in plan.batches_of(geometry) {
            let route = self.dual_source.route(batch.blend());
            let first = self.next_instance()?;
            for op in plan.ops_of(batch) {
                self.op(op, scissor)?;
            }
            let instances = first..self.next_instance()?;
            match runs.last_mut() {
                _ if instances.is_empty() => {}
                Some(last) if last.route == route && !route.reads_destination() => {
                    last.instances.end = instances.end;
                }
                Some(_) | None => runs.push(DrawRun {
                    brushing: Brushing::Shape,
                    mode: batch.blend(),
                    route,
                    instances,
                    reads: (batch.bounds().intersect(scissor))
                        .and_then(|read| read.pixel_range(self.extent))
                        .filter(|_| route.reads_destination()),
                }),
            }
        }
        self.data.steps.push(Step::Geometry {
            target: geometry.target().slot(),
            clear,
            runs,
        });
        Ok(())
    }

    fn op(&mut self, op: &PrimitiveOp, scissor: PixelRect) -> Result<(), DrawError> {
        let quads = instance_quads(op, self.shapes, scissor, self.extent);
        if quads.is_empty() {
            return Ok(());
        }
        let shape = match op.shape() {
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
        let (paint, color) = match &op.paint().brush {
            Brush::Solid(color) => ([BrushKind::Solid.code(), 0, 0, 0], premultiplied(*color)?),
            Brush::Gradient(spec) => (
                [BrushKind::Gradient.code(), self.gradient(spec)?, 0, 0],
                [0.0; 4],
            ),
        };
        let [m0, m1, m2, m3, m4, m5] = op.paint_from_device().matrix();
        let opacity = op.group_opacity().map_or(1.0, UnitInterval::get);
        let (clips, clip_bounds) = self.clip(op.clip())?;
        let record = InstanceRecord {
            quad: [0.0; 4],
            clip_bounds,
            color,
            shape,
            clips,
            paint,
            paint_x: floats([m0, m2, m4, opacity])?,
            paint_y: floats([m1, m3, m5, 0.0])?,
        };
        let records = (quads.iter())
            .map(|quad| {
                Ok(InstanceRecord {
                    quad: floats(range_edges(quad))?,
                    ..record
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let _drawn_after_the_ops_before: Range<u32> = self.push_instances(records)?;
        Ok(())
    }
}

pub(super) fn instance_quads(
    op: &PrimitiveOp,
    shapes: &ShapeArena,
    scissor: PixelRect,
    extent: PixelExtent,
) -> Vec<PixelRange> {
    let Some(quad) = (op.visible_bounds())
        .and_then(|bounds| bounds.intersect(scissor))
        .and_then(|drawn| drawn.pixel_range(extent))
    else {
        return Vec::new();
    };
    let hole = match op.shape() {
        PrimitiveShape::Band { inner, .. } => covered_hole(shapes.shape(*inner), extent),
        PrimitiveShape::RoundedRect(_)
        | PrimitiveShape::Path(_)
        | PrimitiveShape::Shadow { .. } => None,
    };
    edge_quads(&quad, hole)
}

fn covered_hole(inner: &RoundedRectShape, extent: PixelExtent) -> Option<PixelRange> {
    let [m0, m1, m2, m3, m4, m5] = inner.transform().matrix();
    if m1 != 0.0 || m2 != 0.0 {
        return None;
    }
    let rect = inner.rect();
    let radii = inner.radii().clockwise_from_top_left();
    let reach_x = radii.iter().map(|radius| radius.x()).fold(0.0, f64::max) * m0.abs() + 1.0;
    let reach_y = radii.iter().map(|radius| radius.y()).fold(0.0, f64::max) * m3.abs() + 1.0;
    let [x0, x1] = [m0 * rect.min_x() + m4, m0 * rect.max_x() + m4];
    let [y0, y1] = [m3 * rect.min_y() + m5, m3 * rect.max_y() + m5];
    let hole = PixelRect::from_edges(
        x0.min(x1) + reach_x,
        y0.min(y1) + reach_y,
        x0.max(x1) - reach_x,
        y0.max(y1) - reach_y,
    );
    hole.ok()?.pixel_range(extent)
}

fn edge_quads(quad: &PixelRange, hole: Option<PixelRange>) -> Vec<PixelRange> {
    let within = |outer: &Range<u32>, inner: &Range<u32>| {
        inner.start.max(outer.start)..inner.end.min(outer.end)
    };
    let Some(hole) = hole
        .map(|hole| PixelRange {
            columns: within(&quad.columns, &hole.columns),
            rows: within(&quad.rows, &hole.rows),
        })
        .filter(|hole| hole.pixel_count() > 0)
    else {
        return vec![quad.clone()];
    };
    let (columns, rows) = (quad.columns.clone(), quad.rows.clone());
    [
        (columns.clone(), rows.start..hole.rows.start),
        (columns, hole.rows.end..rows.end),
        (quad.columns.start..hole.columns.start, hole.rows.clone()),
        (hole.columns.end..quad.columns.end, hole.rows.clone()),
    ]
    .into_iter()
    .map(|(columns, rows)| PixelRange { columns, rows })
    .filter(|edge| edge.pixel_count() > 0)
    .collect()
}
