// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use super::geometry::field_box;
use lavashell_core::shape::{Hollow, Union, UnionMember};
use lavashell_draw::{
    Clip, ClipShape, ClipSide, ContourField, DrawError, FieldArea, FieldBand, FieldMember,
    FiniteScalar, NonNegativeScalar, UnionField, VectorPoint,
};
use std::sync::Arc;

fn field_member(member: &UnionMember) -> Result<FieldMember, BridgeError> {
    Ok(match member {
        UnionMember::Rounded(shape) => FieldMember::Rounded(field_box(*shape)?),
        UnionMember::Contour(polygon) => FieldMember::Contour(ContourField::new(
            &(polygon.points().iter())
                .map(|point| VectorPoint::new(point.x.get(), point.y.get()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(DrawError::from)?,
        )),
        UnionMember::Hollow(shape) => FieldMember::Hollow {
            outer: field_box(shape.outer())?,
            hole: field_box(shape.hole())?,
        },
    })
}

pub(super) fn hollow_field(hollow: Hollow) -> Result<Arc<UnionField>, BridgeError> {
    Ok(Arc::new(UnionField::new(
        field_member(&UnionMember::Hollow(hollow))?,
        Vec::new(),
        NonNegativeScalar::ZERO,
    )?))
}

pub(super) fn union_field(union: &Union) -> Result<Option<Arc<UnionField>>, BridgeError> {
    let Some((first, rest)) = union.members().split_first() else {
        return Ok(None);
    };
    Ok(Some(Arc::new(UnionField::new(
        field_member(first)?,
        rest.iter().map(field_member).collect::<Result<_, _>>()?,
        NonNegativeScalar::new(union.spacing().get())?,
    )?)))
}

pub(super) fn field_clip(field: &Arc<UnionField>, side: ClipSide) -> Clip {
    Clip {
        shape: ClipShape::Field(Arc::clone(field)),
        side,
    }
}

pub(super) fn below(level: f64) -> Result<FieldArea, BridgeError> {
    Ok(FieldArea::Below(FiniteScalar::new(level)?))
}

pub(super) fn between(inner: f64, outer: f64) -> Result<FieldArea, BridgeError> {
    Ok(FieldArea::Between(FieldBand::new(
        FiniteScalar::new(inner)?,
        FiniteScalar::new(outer)?,
    )?))
}
