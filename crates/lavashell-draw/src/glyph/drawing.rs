// SPDX-License-Identifier: GPL-3.0-only
use super::{
    GlyphMask, GlyphMaskKey, GlyphsShape, PLACEMENT_SHIFT_PX, PositionedGlyph, RunGlyph,
    SubpixelOrigin,
};
use crate::DrawError;
use crate::geometry::{AffineTransform, PixelRect, pixel_at_or_below};
use crate::path::{FillRule, PathData, flatten_path};
use crate::scalar::{NonNegativeScalar, PositiveScalar};
use crate::shape::PathShape;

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
        let scale = uniform_scale(self.transform);
        let all_within = self.entirely_within(area);
        let (failed, shift, glyphs) = self.reach_inputs();
        failed
            .into_iter()
            .map(Err)
            .chain((glyphs.iter()).filter_map(move |glyph| {
                if !all_within {
                    match self.reach_of(glyph, shift) {
                        Ok(reach) if !reach.overlaps(area) => return None,
                        Ok(_) => {}
                        Err(error) => return Some(Err(error)),
                    }
                }
                Some(self.drawing_of(glyph, scale))
            }))
    }

    pub fn reach_of_each_glyph(&self) -> impl Iterator<Item = Result<PixelRect, DrawError>> + '_ {
        let (failed, shift, glyphs) = self.reach_inputs();
        failed
            .into_iter()
            .map(Err)
            .chain((glyphs.iter()).map(move |glyph| self.reach_of(glyph, shift)))
    }

    fn reach_inputs(&self) -> (Option<DrawError>, NonNegativeScalar, &[PositionedGlyph]) {
        match NonNegativeScalar::new(PLACEMENT_SHIFT_PX) {
            Ok(shift) => (None, shift, self.run().glyphs()),
            Err(error) => (Some(error), NonNegativeScalar::ZERO, &[]),
        }
    }

    fn entirely_within(&self, area: PixelRect) -> bool {
        !area.is_empty()
            && self.bounds.min_x() >= area.min_x()
            && self.bounds.min_y() >= area.min_y()
            && self.bounds.max_x() <= area.max_x()
            && self.bounds.max_y() <= area.max_y()
            && area.min_x() + PLACEMENT_SHIFT_PX > area.min_x()
            && area.min_y() + PLACEMENT_SHIFT_PX > area.min_y()
            && area.max_x() - PLACEMENT_SHIFT_PX < area.max_x()
            && area.max_y() - PLACEMENT_SHIFT_PX < area.max_y()
    }

    fn reach_of(
        &self,
        glyph: &PositionedGlyph,
        shift: NonNegativeScalar,
    ) -> Result<PixelRect, DrawError> {
        self.transform
            .transform_rect_bounds(glyph.ink)
            .and_then(|ink| ink.grown(shift))
    }

    fn drawing_of(
        &self,
        glyph: &PositionedGlyph,
        scale: Option<f64>,
    ) -> Result<GlyphDrawing, DrawError> {
        let RunGlyph {
            face,
            glyph: id,
            size,
        } = glyph.glyph;
        let kind = self.run().kind();
        let Some(scale) = scale else {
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

fn uniform_scale(transform: AffineTransform) -> Option<f64> {
    let [[x_scale, x_skew], [y_skew, y_scale]] = transform.linear();
    let uniform =
        x_skew == 0.0 && y_skew == 0.0 && x_scale > 0.0 && x_scale.total_cmp(&y_scale).is_eq();
    uniform.then_some(x_scale)
}

#[cfg(test)]
mod tests;
