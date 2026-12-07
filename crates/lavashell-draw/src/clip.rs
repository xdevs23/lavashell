// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::field::{FieldArea, UnionField};
use crate::geometry::{AffineTransform, PixelRect, RoundedRect};
use crate::path::{FillRule, PathData};
use crate::primitive::{LoweringScope, PathCache};
use crate::scene::DrawnArea;
use crate::shape::{FieldShape, PathShape, RoundedRectShape, ShapeArena};
use lavashell_enum_values::enum_with_values;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum ClipShape {
    Rect(PixelRect),
    RoundedRect(RoundedRect),
    Path { path: Arc<PathData>, rule: FillRule },
    Field(Arc<UnionField>),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ClipSide {
        Inside,
        Outside,
    }

    pub const ALL;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub shape: ClipShape,
    pub side: ClipSide,
}

impl From<PixelRect> for Clip {
    fn from(rect: PixelRect) -> Self {
        Self {
            shape: ClipShape::Rect(rect),
            side: ClipSide::Inside,
        }
    }
}

impl From<RoundedRect> for Clip {
    fn from(shape: RoundedRect) -> Self {
        Self {
            shape: ClipShape::RoundedRect(shape),
            side: ClipSide::Inside,
        }
    }
}

impl Clip {
    pub(crate) fn drawn_area(&self, transform: AffineTransform) -> Result<DrawnArea, DrawError> {
        match (self.side, &self.shape) {
            (ClipSide::Outside, _) => Ok(DrawnArea::Everywhere),
            (ClipSide::Inside, ClipShape::Rect(rect)) => transform
                .transform_rect_bounds(*rect)
                .map(DrawnArea::Within),
            (ClipSide::Inside, ClipShape::RoundedRect(shape)) => transform
                .transform_rect_bounds(shape.rect)
                .map(DrawnArea::Within),
            (ClipSide::Inside, ClipShape::Path { path, .. }) if path.has_no_points() => {
                Ok(DrawnArea::Nothing)
            }
            (ClipSide::Inside, ClipShape::Path { path, .. }) => {
                path.bounds_under(transform).map(DrawnArea::Within)
            }
            (ClipSide::Inside, ClipShape::Field(field)) => transform
                .transform_rect_bounds(field.extent())
                .map(DrawnArea::Within),
        }
    }
}

impl LoweringScope {
    pub fn clipped_by(
        self,
        clip: &Clip,
        shapes: &mut ShapeArena,
        paths: &mut PathCache,
    ) -> Result<Option<Self>, DrawError> {
        let transform = self.transform;
        let side = clip.side;
        let clip = match &clip.shape {
            ClipShape::Rect(rect) => shapes.clip_by_rounded_rect(
                self.clip,
                &RoundedRectShape::new(RoundedRect::sharp(*rect), transform)?,
                side,
            ),
            ClipShape::RoundedRect(shape) => shapes.clip_by_rounded_rect(
                self.clip,
                &RoundedRectShape::new(*shape, transform)?,
                side,
            ),
            ClipShape::Path { path, rule } => {
                match PathShape::of_segments(paths.segments(path, transform)?, *rule)? {
                    Some(path) => shapes.clip_by_path(self.clip, path, side),
                    None => return Ok(self.clipped_by_nothing(side)),
                }
            }
            ClipShape::Field(field) => {
                match FieldShape::lowered(field, FieldArea::INSIDE, transform, shapes)? {
                    Some(field) => shapes.clip_by_field(self.clip, field, side),
                    None => return Ok(self.clipped_by_nothing(side)),
                }
            }
        };
        Ok(clip.map(|clip| Self {
            clip: Some(clip),
            ..self
        }))
    }

    fn clipped_by_nothing(self, side: ClipSide) -> Option<Self> {
        match side {
            ClipSide::Inside => None,
            ClipSide::Outside => Some(self),
        }
    }
}

#[cfg(test)]
mod tests;
