// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{CornerRadii, CornerRadius, PixelRect, RoundedRect};
use crate::path::PathData;
use crate::scalar::{NonNegativeScalar, PositiveScalar, narrow_f64_to_f32};
use std::iter;

mod area;
mod contour;
mod trace;

#[cfg(test)]
mod tests;

pub use area::{FieldArea, FieldBand};
pub use contour::ContourField;

// https://iquilezles.org/articles/smin/
pub const SMOOTH_MIN_QUADRATIC_FACTOR: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExactField {
    pub gradient: [f64; 2],
    pub distance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedBox {
    origin: [f64; 2],
    size: [f64; 2],
    radii: [f64; 4],
}

struct QuadrantOffset {
    local: [f64; 2],
    radius: f64,
    beyond_corner: [f64; 2],
    outside: [f64; 2],
    outside_length: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldMember {
    Rounded(RoundedBox),
    Contour(ContourField),
    Hollow { outer: RoundedBox, hole: RoundedBox },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UnionField {
    first: FieldMember,
    rest: Vec<FieldMember>,
    blend: f64,
    extent: PixelRect,
}

#[must_use]
pub const fn union_blend_width(spacing: NonNegativeScalar) -> f64 {
    spacing.get() / (2.0 * SMOOTH_MIN_QUADRATIC_FACTOR)
}

fn smooth_share(a: f64, b: f64, blend: f64) -> f64 {
    if blend > 0.0 {
        (blend - (a - b).abs()).max(0.0) / blend
    } else {
        0.0
    }
}

fn distance_to_box_at_least(min: [f64; 2], max: [f64; 2], point: [f64; 2]) -> f64 {
    [0, 1]
        .map(|axis| (min[axis] - point[axis]).max(point[axis] - max[axis]))
        .into_iter()
        .fold(f64::NEG_INFINITY, f64::max)
}

fn farther(distance: f64, other: f64) -> f64 {
    if distance > other { distance } else { other }
}

pub(crate) fn narrowed<const VALUES: usize>(
    values: [f64; VALUES],
) -> Result<[f64; VALUES], DrawError> {
    let mut narrowed = values;
    for value in &mut narrowed {
        *value = f64::from(narrow_f64_to_f32(*value)?);
    }
    Ok(narrowed)
}

fn smooth_min(a: f64, b: f64, blend: f64) -> f64 {
    let share = smooth_share(a, b, blend);
    a.min(b) - share * share * blend * SMOOTH_MIN_QUADRATIC_FACTOR
}

impl RoundedBox {
    #[must_use]
    pub fn sharp(rect: PixelRect) -> Self {
        Self {
            origin: [rect.min_x(), rect.min_y()],
            size: [rect.width(), rect.height()],
            radii: [0.0; 4],
        }
    }

    pub fn of(shape: &RoundedRect) -> Result<Self, DrawError> {
        let mut radii = [0.0; 4];
        for (radius, corner) in radii.iter_mut().zip(shape.radii.corners()) {
            let (x, y) = (corner.x().get(), corner.y().get());
            if x.total_cmp(&y).is_ne() {
                return Err(DrawError::EllipticalFieldCorner { x, y });
            }
            *radius = x
                .min(shape.rect.width() * 0.5)
                .min(shape.rect.height() * 0.5);
        }
        Ok(Self {
            radii,
            ..Self::sharp(shape.rect)
        })
    }

    #[must_use]
    pub fn grown(self, distance: f64) -> Option<Self> {
        let size = self.size.map(|length| length + 2.0 * distance);
        (size.iter().all(|length| *length > 0.0)).then(|| Self {
            origin: self.origin.map(|at| at - distance),
            size,
            radii: self.radii.map(|radius| (radius + distance).max(0.0)),
        })
    }

    pub fn rounded_rect(self) -> Result<RoundedRect, DrawError> {
        let ([x, y], [width, height]) = (self.origin, self.size);
        let [top_left, top_right, bottom_right, bottom_left] =
            self.radii.map(CornerRadius::circular);
        Ok(RoundedRect::new(
            PixelRect::from_origin_size(x, y, width, height)?,
            CornerRadii::new(top_left?, top_right?, bottom_right?, bottom_left?),
        ))
    }

    fn bounds(self) -> Result<PixelRect, DrawError> {
        let ([x, y], [width, height]) = (self.origin, self.size);
        PixelRect::from_origin_size(x, y, width, height)
    }

    fn narrowed(self) -> Result<Self, DrawError> {
        Ok(Self {
            origin: narrowed(self.origin)?,
            size: narrowed(self.size)?,
            radii: narrowed(self.radii)?,
        })
    }

    #[must_use]
    pub const fn origin(self) -> [f64; 2] {
        self.origin
    }

    #[must_use]
    pub const fn size(self) -> [f64; 2] {
        self.size
    }

    #[must_use]
    pub const fn radii(self) -> [f64; 4] {
        self.radii
    }

    #[must_use]
    pub fn half_size(self) -> [f64; 2] {
        self.size.map(|length| length * 0.5)
    }

    #[must_use]
    pub fn offset_from_center(self, point: [f64; 2]) -> [f64; 2] {
        let half = self.half_size();
        [0, 1].map(|axis| point[axis] - self.origin[axis] - half[axis])
    }

    #[must_use]
    pub fn encloses(self, inner: Self) -> bool {
        let ([x, y], [width, height]) = (inner.origin, inner.size);
        let [top_left, top_right, bottom_right, bottom_left] = inner.radii;
        [
            ([x + top_left, y + top_left], top_left),
            ([x + width - top_right, y + top_right], top_right),
            (
                [x + width - bottom_right, y + height - bottom_right],
                bottom_right,
            ),
            ([x + bottom_left, y + height - bottom_left], bottom_left),
        ]
        .into_iter()
        .all(|(centre, radius)| self.distance(centre) < -radius)
    }

    fn distance_at_least(self, point: [f64; 2]) -> f64 {
        let far_corner = [0, 1].map(|axis| self.origin[axis] + self.size[axis]);
        distance_to_box_at_least(self.origin, far_corner, point)
    }

    fn quadrant_offset(self, point: [f64; 2]) -> QuadrantOffset {
        let (half, local) = (self.half_size(), self.offset_from_center(point));
        let [top_left, top_right, bottom_right, bottom_left] = self.radii;
        let radius = match (local[0] > 0.0, local[1] > 0.0) {
            (true, true) => bottom_right,
            (true, false) => top_right,
            (false, true) => bottom_left,
            (false, false) => top_left,
        };
        let beyond_corner = [0, 1].map(|axis| local[axis].abs() - half[axis] + radius);
        let outside = beyond_corner.map(|axis| axis.max(0.0));
        QuadrantOffset {
            local,
            radius,
            beyond_corner,
            outside,
            outside_length: libm::hypot(outside[0], outside[1]),
        }
    }

    #[must_use]
    pub fn distance(self, point: [f64; 2]) -> f64 {
        self.quadrant_offset(point).distance()
    }

    #[must_use]
    pub fn exact(self, point: [f64; 2]) -> ExactField {
        let offset = self.quadrant_offset(point);
        let distance = offset.distance();
        let QuadrantOffset {
            local,
            beyond_corner,
            outside,
            outside_length,
            ..
        } = offset;
        let side = local.map(|axis| if axis > 0.0 { 1.0 } else { -1.0 });
        let gradient = if outside_length > 0.0 {
            outside.map(|axis| axis / outside_length)
        } else if beyond_corner[0] > beyond_corner[1] {
            [1.0, 0.0]
        } else {
            [0.0, 1.0]
        };
        ExactField {
            gradient: [gradient[0] * side[0], gradient[1] * side[1]],
            distance,
        }
    }
}

impl QuadrantOffset {
    fn distance(&self) -> f64 {
        let q = self.beyond_corner;
        q[0].max(q[1]).min(0.0) + self.outside_length - self.radius
    }
}

impl ExactField {
    #[must_use]
    pub fn union_weights(self, other: Self, blend: f64) -> [f64; 2] {
        let far_share = smooth_share(self.distance, other.distance, blend) * 0.5;
        if self.distance < other.distance {
            [1.0 - far_share, far_share]
        } else {
            [far_share, 1.0 - far_share]
        }
    }

    #[must_use]
    pub fn smooth_union(self, other: Self, blend: f64) -> Self {
        let [own, others] = self.union_weights(other, blend);
        Self {
            gradient: [0, 1].map(|axis| own * self.gradient[axis] + others * other.gradient[axis]),
            distance: smooth_min(self.distance, other.distance, blend),
        }
    }

    pub(crate) fn farther(self, other: Self) -> Self {
        if self.distance > other.distance {
            self
        } else {
            other
        }
    }

    fn negated(self) -> Self {
        Self {
            gradient: self.gradient.map(|axis| -axis),
            distance: -self.distance,
        }
    }
}

impl FieldMember {
    #[must_use]
    pub fn exact(&self, point: [f64; 2]) -> ExactField {
        match self {
            Self::Rounded(shape) => shape.exact(point),
            Self::Contour(contour) => contour.exact(point),
            Self::Hollow { outer, hole } => {
                (outer.exact(point)).farther(hole.exact(point).negated())
            }
        }
    }

    fn distance(&self, point: [f64; 2]) -> f64 {
        match self {
            Self::Rounded(shape) => shape.distance(point),
            Self::Contour(contour) => contour.exact(point).distance,
            Self::Hollow { outer, hole } => farther(outer.distance(point), -hole.distance(point)),
        }
    }

    pub(crate) fn bounds(&self) -> Result<PixelRect, DrawError> {
        match self {
            Self::Rounded(shape) | Self::Hollow { outer: shape, .. } => shape.bounds(),
            Self::Contour(contour) => {
                let [[min_x, min_y], [max_x, max_y]] = contour.bounds();
                PixelRect::from_edges(min_x, min_y, max_x, max_y)
            }
        }
    }

    fn narrowed(&self) -> Result<Self, DrawError> {
        Ok(match self {
            Self::Rounded(shape) => Self::Rounded(shape.narrowed()?),
            Self::Contour(contour) => Self::Contour(contour.narrowed()?),
            Self::Hollow { outer, hole } => Self::Hollow {
                outer: outer.narrowed()?,
                hole: hole.narrowed()?,
            },
        })
    }

    fn distance_at_least(&self, point: [f64; 2]) -> f64 {
        match self {
            Self::Rounded(shape) | Self::Hollow { outer: shape, .. } => {
                shape.distance_at_least(point)
            }
            Self::Contour(contour) => {
                let [min, max] = contour.bounds();
                distance_to_box_at_least(min, max, point)
            }
        }
    }
}

impl UnionField {
    pub fn new(
        first: FieldMember,
        rest: Vec<FieldMember>,
        spacing: NonNegativeScalar,
    ) -> Result<Self, DrawError> {
        Self::blended(first, rest, union_blend_width(spacing))
    }

    fn blended(first: FieldMember, rest: Vec<FieldMember>, blend: f64) -> Result<Self, DrawError> {
        let extent = (rest.iter()).try_fold(first.bounds()?, |extent, member| {
            Ok::<_, DrawError>(extent.union(member.bounds()?))
        })?;
        Ok(Self {
            first,
            rest,
            blend,
            extent,
        })
    }

    pub fn members(&self) -> impl Iterator<Item = &FieldMember> {
        iter::once(&self.first).chain(&self.rest)
    }

    #[must_use]
    pub const fn blend(&self) -> f64 {
        self.blend
    }

    #[must_use]
    pub const fn extent(&self) -> PixelRect {
        self.extent
    }

    pub fn narrowed(&self) -> Result<Self, DrawError> {
        Self::blended(
            self.first.narrowed()?,
            (self.rest.iter())
                .map(FieldMember::narrowed)
                .collect::<Result<_, _>>()?,
            f64::from(narrow_f64_to_f32(self.blend)?),
        )
    }

    #[must_use]
    pub fn exact_among(
        &self,
        point: [f64; 2],
        mut chosen: impl FnMut(usize) -> bool,
    ) -> Option<ExactField> {
        let union = (self.members().enumerate())
            .filter(|&(index, _)| chosen(index))
            .map(|(_, member)| member.exact(point))
            .reduce(|union, member| union.smooth_union(member, self.blend))?;
        Some(union.farther(RoundedBox::sharp(self.extent).exact(point)))
    }

    fn leaves_unblended(&self, member: &FieldMember, point: [f64; 2], union: f64) -> bool {
        member.distance_at_least(point) > union + self.blend
    }

    #[must_use]
    pub fn exact(&self, point: [f64; 2]) -> ExactField {
        (self.rest.iter())
            .fold(self.first.exact(point), |union, member| {
                if self.leaves_unblended(member, point, union.distance) {
                    union
                } else {
                    union.smooth_union(member.exact(point), self.blend)
                }
            })
            .farther(RoundedBox::sharp(self.extent).exact(point))
    }

    #[must_use]
    pub fn distance(&self, point: [f64; 2]) -> f64 {
        let union = (self.rest.iter()).fold(self.first.distance(point), |union, member| {
            if self.leaves_unblended(member, point, union) {
                union
            } else {
                smooth_min(union, member.distance(point), self.blend)
            }
        });
        farther(union, RoundedBox::sharp(self.extent).distance(point))
    }

    pub fn zero_level(&self, pixel: PositiveScalar) -> Result<PathData, DrawError> {
        trace::zero_level(self, pixel)
    }
}
