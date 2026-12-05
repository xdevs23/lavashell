// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::ExactField;

pub(crate) fn union_of_exact_fields(
    first: ExactField,
    rest: impl IntoIterator<Item = ExactField>,
    blend: f64,
    extent: ExactField,
) -> ExactField {
    let union = (rest.into_iter()).fold(first, |union, member| union.smooth_union(member, blend));
    if union.distance > extent.distance {
        union
    } else {
        extent
    }
}

pub(crate) fn smooth_intersection(field: ExactField, other: ExactField, blend: f64) -> ExactField {
    negated(negated(field).smooth_union(negated(other), blend))
}

fn negated(field: ExactField) -> ExactField {
    ExactField {
        gradient: field.gradient.map(|axis| -axis),
        distance: -field.distance,
    }
}
