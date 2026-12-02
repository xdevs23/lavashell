// SPDX-License-Identifier: GPL-3.0-only
use super::{
    GlyphMask, GlyphMaskKey, GlyphsShape, PLACEMENT_SHIFT_PX, PositionedGlyph, RunGlyph,
    SubpixelOrigin,
};
use crate::DrawError;
use crate::coverage::PixelCoverage;
use crate::geometry::{AffineTransform, PixelRect, pixel_at_or_below};
use crate::path::{FillRule, PathData, flatten_path};
use crate::primitive::PrimitiveOp;
use crate::scalar::{NonNegativeScalar, PositiveScalar};
use crate::shape::{PathShape, ShapeArena};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlyphDrawing {
    Mask {
        key: GlyphMaskKey,
        origin: [i32; 2],
    },
    Outline {
        key: GlyphMaskKey,
        transform: AffineTransform,
    },
}

impl GlyphsShape {
    pub fn drawings_within(
        &self,
        area: PixelRect,
    ) -> impl Iterator<Item = Result<GlyphDrawing, DrawError>> + '_ {
        (self.run().glyphs().iter())
            .zip(self.reach_of_each_glyph())
            .filter_map(move |(glyph, reach)| match reach {
                Ok(reach) if !reach.overlaps(area) => None,
                Ok(_) => Some(self.drawing_of(glyph)),
                Err(error) => Some(Err(error)),
            })
    }

    pub fn reach_of_each_glyph(&self) -> impl Iterator<Item = Result<PixelRect, DrawError>> + '_ {
        (self.run().glyphs().iter()).map(|glyph| {
            (self.transform.transform_rect_bounds(glyph.ink))
                .and_then(|ink| ink.grown(NonNegativeScalar::new(PLACEMENT_SHIFT_PX)?))
        })
    }

    fn drawing_of(&self, glyph: &PositionedGlyph) -> Result<GlyphDrawing, DrawError> {
        let RunGlyph {
            face,
            glyph: id,
            size,
        } = glyph.glyph;
        let kind = self.run().kind();
        let Some(scale) = uniform_scale(self.transform) else {
            let at_origin = AffineTransform::translation(glyph.origin.x(), glyph.origin.y())?;
            let key = GlyphMaskKey {
                face,
                glyph: id,
                size,
                subpixel: SubpixelOrigin::Zero,
                kind,
            };
            return Ok(GlyphDrawing::Outline {
                key,
                transform: self.transform.concat(at_origin)?,
            });
        };
        let (x, y) = self.transform.apply(glyph.origin.x(), glyph.origin.y());
        let (left, subpixel) = self.run().positioning.split(x)?;
        let baseline = pixel_at_or_below(y + 0.5)?;
        Ok(GlyphDrawing::Mask {
            key: GlyphMaskKey {
                face,
                glyph: id,
                size: PositiveScalar::new(size.get() * scale)?,
                subpixel,
                kind,
            },
            origin: [left, baseline],
        })
    }
}

impl GlyphMask {
    pub fn top_left_at(&self, origin: [i32; 2]) -> Result<[i32; 2], DrawError> {
        let [x, y] = origin;
        (x.checked_add(self.left()))
            .zip(y.checked_add(self.top()))
            .map(|(left, top)| [left, top])
            .ok_or(DrawError::GeometryOverflow)
    }
}

impl PathShape {
    pub fn of_glyph_outline(
        outline: &PathData,
        transform: AffineTransform,
    ) -> Result<Option<Self>, DrawError> {
        Self::of_segments(flatten_path(outline, transform)?.into(), FillRule::NonZero)
    }
}

impl PixelCoverage {
    pub fn of_glyph_outline(
        outline: &PathData,
        transform: AffineTransform,
        op: &PrimitiveOp,
        shapes: &ShapeArena,
    ) -> Result<Option<(Self, PixelRect)>, DrawError> {
        Ok(
            PathShape::of_glyph_outline(outline, transform)?.map(|shape| {
                let coverage = Self::of_path_under(&shape, op.clip(), op.placement(), shapes);
                (coverage, op.placement().device_rect(shape.bounds()))
            }),
        )
    }
}

fn uniform_scale(transform: AffineTransform) -> Option<f64> {
    let [[x_scale, x_skew], [y_skew, y_scale]] = transform.linear();
    let uniform =
        x_skew == 0.0 && y_skew == 0.0 && x_scale > 0.0 && x_scale.total_cmp(&y_scale).is_eq();
    uniform.then_some(x_scale)
}
