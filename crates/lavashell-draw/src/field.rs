// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{PixelRect, RoundedRect};
use crate::path::PathData;
use crate::scalar::{NonNegativeScalar, PositiveScalar};

mod contour;
mod trace;

#[cfg(test)]
mod tests;

pub use contour::ContourField;

// https://iquilezles.org/articles/smin/
const SMOOTH_MIN_QUADRATIC_FACTOR: f64 = 0.25;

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
            *radius = x;
        }
        Ok(Self {
            radii,
            ..Self::sharp(shape.rect)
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
    pub fn exact(self, point: [f64; 2]) -> ExactField {
        let (half, local) = (self.half_size(), self.offset_from_center(point));
        let side = local.map(|axis| if axis > 0.0 { 1.0 } else { -1.0 });
        let [top_left, top_right, bottom_right, bottom_left] = self.radii;
        let radius = match (local[0] > 0.0, local[1] > 0.0) {
            (true, true) => bottom_right,
            (true, false) => top_right,
            (false, true) => bottom_left,
            (false, false) => top_left,
        };
        let q = [0, 1].map(|axis| local[axis].abs() - half[axis] + radius);
        let outside = q.map(|q| q.max(0.0));
        let outside_length = libm::hypot(outside[0], outside[1]);
        let gradient = if outside_length > 0.0 {
            outside.map(|axis| axis / outside_length)
        } else if q[0] > q[1] {
            [1.0, 0.0]
        } else {
            [0.0, 1.0]
        };
        ExactField {
            gradient: [gradient[0] * side[0], gradient[1] * side[1]],
            distance: q[0].max(q[1]).min(0.0) + outside_length - radius,
        }
    }
}

impl ExactField {
    #[must_use]
    pub fn of_union(
        first: Self,
        rest: impl IntoIterator<Item = Self>,
        blend: f64,
        extent: Self,
    ) -> Self {
        (rest.into_iter())
            .fold(first, |union, member| union.smooth_union(member, blend))
            .farther(extent)
    }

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

    fn farther(self, other: Self) -> Self {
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

    #[must_use]
    pub fn smooth_intersection(self, other: Self, blend: f64) -> Self {
        (self.negated())
            .smooth_union(other.negated(), blend)
            .negated()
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
}

impl UnionField {
    #[must_use]
    pub const fn new(
        first: FieldMember,
        rest: Vec<FieldMember>,
        spacing: NonNegativeScalar,
        extent: PixelRect,
    ) -> Self {
        Self {
            first,
            rest,
            blend: union_blend_width(spacing),
            extent,
        }
    }

    #[must_use]
    pub fn exact(&self, point: [f64; 2]) -> ExactField {
        ExactField::of_union(
            self.first.exact(point),
            self.rest.iter().map(|member| member.exact(point)),
            self.blend,
            RoundedBox::sharp(self.extent).exact(point),
        )
    }

    pub fn zero_level(&self, pixel: PositiveScalar) -> Result<PathData, DrawError> {
        trace::zero_level(self.extent, pixel, |point| self.exact(point))
    }
}
