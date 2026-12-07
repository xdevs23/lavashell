// SPDX-License-Identifier: GPL-3.0-only
use super::field::{below, field_clip, hollow_field, union_field};
use super::silhouette::{Silhouette, Spread};
use super::{BridgeError, Recording, pixel_rect};
use lavashell_core::shape::Shape;
use lavashell_draw::{Clip, ClipSide, FieldArea, LeafDraft, Paint, PixelRect, UnionField};
use std::sync::Arc;

pub(super) enum ShapeArea {
    Outline(Silhouette),
    Field {
        field: Arc<UnionField>,
        bounds: PixelRect,
    },
}

pub(super) enum SpreadArea<'area> {
    Outline(&'area Silhouette, Spread),
    Field(&'area Arc<UnionField>, FieldArea),
}

impl ShapeArea {
    pub(super) fn of(
        shape: &Shape,
        recording: &Recording<'_>,
    ) -> Result<Option<Self>, BridgeError> {
        let field = match shape {
            Shape::Rounded(_) | Shape::Contour(_) => {
                return Ok(Some(Self::Outline(Silhouette::of(shape, recording)?)));
            }
            Shape::Hollow(hollow) => hollow_field(*hollow)?,
            Shape::Union(union) => match union_field(union)? {
                Some(field) => field,
                None => return Ok(None),
            },
        };
        Ok(Some(Self::Field {
            field,
            bounds: pixel_rect(shape.bounds())?,
        }))
    }

    pub(super) fn bounds(&self) -> Result<PixelRect, BridgeError> {
        match self {
            Self::Outline(silhouette) => silhouette.bounds(),
            Self::Field { bounds, .. } => Ok(*bounds),
        }
    }

    pub(super) fn clip(&self, side: ClipSide) -> Clip {
        match self {
            Self::Outline(silhouette) => silhouette.clip(side),
            Self::Field { field, .. } => field_clip(field, side),
        }
    }

    pub(super) fn spread_by(&self, distance: f64) -> Result<SpreadArea<'_>, BridgeError> {
        Ok(match self {
            Self::Outline(silhouette) => SpreadArea::Outline(silhouette, Spread::by(distance)?),
            Self::Field { field, .. } => SpreadArea::Field(field, below(distance)?),
        })
    }
}

impl SpreadArea<'_> {
    pub(super) fn fill(&self, paint: Paint, leaf: &mut LeafDraft) {
        match self {
            Self::Outline(silhouette, spread) => silhouette.fill_spread(spread, paint, leaf),
            Self::Field(field, area) => leaf.fill_field(Arc::clone(field), *area, paint),
        }
    }
}
