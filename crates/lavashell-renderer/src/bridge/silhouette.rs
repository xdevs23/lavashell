// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::{field_box, polygon_contour, rounded_rect_contour};
use super::{BridgeError, Recording, pixel_rect};
use lavashell_core::prelude::Rect;
use lavashell_core::shape::{Hollow, RoundedRect, Shape, Union, UnionMember};
use lavashell_draw::{
    BlendMode, Clip, ClipShape, ClipSide, ContourField, DrawError, FieldMember, FillRule, Group,
    LeafDraft, NonNegativeScalar, Paint, PathContour, PathData, PixelRect, PositiveScalar, Stroke,
    StrokeCap, StrokeJoin, UnionField, UnitInterval, VectorPoint,
};
use std::sync::Arc;

pub(super) struct Silhouette {
    path: Arc<PathData>,
    bounds: Rect,
}

pub(super) enum Spread {
    Unchanged,
    Grown(Stroke),
    Shrunk(Stroke),
}

impl Spread {
    pub fn by(distance: f64) -> Result<Self, BridgeError> {
        let stroke = |distance: f64| {
            Ok::<_, BridgeError>(outline_stroke(PositiveScalar::new(2.0 * distance.abs())?))
        };
        Ok(if distance > 0.0 {
            Self::Grown(stroke(distance)?)
        } else if distance < 0.0 {
            Self::Shrunk(stroke(distance)?)
        } else {
            Self::Unchanged
        })
    }
}

pub(super) const fn outline_stroke(width: PositiveScalar) -> Stroke {
    Stroke {
        width,
        join: StrokeJoin::Round,
        cap: StrokeCap::Butt,
    }
}

fn field_member(member: &UnionMember) -> Result<FieldMember, BridgeError> {
    Ok(match member {
        UnionMember::Rounded(shape) => FieldMember::Rounded(field_box(*shape)?),
        UnionMember::Contour(polygon) => FieldMember::Contour(ContourField::new(
            &(polygon.points().iter())
                .map(|point| VectorPoint::new(point.x.get(), point.y.get()))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        UnionMember::Hollow(shape) => FieldMember::Hollow {
            outer: field_box(shape.outer())?,
            hole: field_box(shape.hole())?,
        },
    })
}

fn hollow_field(hollow: Hollow) -> Result<Option<UnionField>, BridgeError> {
    Ok(Some(UnionField::new(
        field_member(&UnionMember::Hollow(hollow))?,
        Vec::new(),
        NonNegativeScalar::ZERO,
        pixel_rect(hollow.outer().rect)?,
    )))
}

fn union_field(union: &Union) -> Result<Option<UnionField>, BridgeError> {
    let Some((first, rest)) = union.members().split_first() else {
        return Ok(None);
    };
    Ok(Some(UnionField::new(
        field_member(first)?,
        rest.iter().map(field_member).collect::<Result<_, _>>()?,
        NonNegativeScalar::new(union.spacing().get())?,
        pixel_rect(union.bounds())?,
    )))
}

fn rounded_contour(shape: RoundedRect) -> Result<PathContour, BridgeError> {
    let corners = (shape.fitted_corners()).map_err(BridgeError::CornerRadii)?;
    Ok(rounded_rect_contour(shape.rect, corners)?)
}

fn enclosed_hole_outline(hollow: Hollow) -> Result<Option<PathData>, BridgeError> {
    let (outer, hole) = (hollow.outer(), hollow.hole());
    if !field_box(outer)?.encloses(field_box(hole)?) {
        return Ok(None);
    }
    Ok(Some(PathData::from_contours(vec![
        rounded_contour(outer)?,
        rounded_contour(hole)?,
    ])))
}

fn traced(field: Option<UnionField>, recording: &Recording<'_>) -> Result<PathData, BridgeError> {
    Ok(match field {
        Some(field) => field.zero_level(PositiveScalar::new(recording.local_pixel_size())?)?,
        None => PathData::from_contours(Vec::new()),
    })
}

impl Silhouette {
    pub fn of(shape: &Shape, recording: &Recording<'_>) -> Result<Self, BridgeError> {
        let path = match shape {
            Shape::Rounded(shape) => {
                Arc::new(PathData::from_contours(vec![rounded_contour(*shape)?]))
            }
            Shape::Contour(polygon) => Arc::new(PathData::from_contours(vec![polygon_contour(
                polygon.points(),
            )?])),
            Shape::Hollow(hollow) => match enclosed_hole_outline(*hollow)? {
                Some(path) => Arc::new(path),
                None => Arc::new(traced(hollow_field(*hollow)?, recording)?),
            },
            Shape::Union(union) => Arc::new(traced(union_field(union)?, recording)?),
        };
        Ok(Self {
            path,
            bounds: shape.bounds(),
        })
    }

    pub fn contour_field(&self) -> Result<ContourField, DrawError> {
        ContourField::of_even_odd_path(&self.path)
    }

    pub fn bounds(&self) -> Result<PixelRect, BridgeError> {
        Ok(pixel_rect(self.bounds)?)
    }

    pub fn clip(&self, side: ClipSide) -> Clip {
        Clip {
            shape: ClipShape::Path {
                path: Arc::clone(&self.path),
                rule: FillRule::EvenOdd,
            },
            side,
        }
    }

    pub fn fill(&self, paint: Paint, leaf: &mut LeafDraft) {
        leaf.fill_path(Arc::clone(&self.path), FillRule::EvenOdd, paint);
    }

    pub fn stroke(&self, stroke: Stroke, paint: Paint, leaf: &mut LeafDraft) {
        leaf.stroke_path(Arc::clone(&self.path), stroke, paint);
    }

    pub fn fill_spread(&self, spread: &Spread, paint: Paint, leaf: &mut LeafDraft) {
        match spread {
            Spread::Unchanged => self.fill(paint, leaf),
            Spread::Grown(stroke) => {
                self.fill(paint.clone(), leaf);
                self.stroke(*stroke, paint, leaf);
            }
            Spread::Shrunk(stroke) => {
                leaf.grouped(Group::with_opacity(UnitInterval::ONE), |shrunk| {
                    self.fill(paint.clone(), shrunk);
                    self.stroke(*stroke, paint.with_blend(BlendMode::DstOut), shrunk);
                });
            }
        }
    }
}
