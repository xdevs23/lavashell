// SPDX-License-Identifier: GPL-3.0-only
use crate::exact_field::smooth_intersection;
use lavashell_draw::{ContourField, ExactField, RoundedBox};

#[cfg(test)]
mod tests;

const LENS_LENGTH_PER_RADIUS: f64 = 0.6;
const SHORTEST_LENS_LENGTH: f64 = 10.0;
const BOX_INTERSECTION_BLEND_RADIUS: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LensField {
    pub(crate) field: ExactField,
    pub(crate) length: f64,
}

fn lens_length(radius: f64) -> f64 {
    (radius * LENS_LENGTH_PER_RADIUS).max(SHORTEST_LENS_LENGTH)
}

fn smoothstep(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn blended_radius(shape: RoundedBox, local: [f64; 2]) -> f64 {
    let [top_left, top_right, bottom_right, bottom_left] = shape.radii();
    let band = lens_length(top_left.max(top_right).max(bottom_right.max(bottom_left)));
    let right = smoothstep(-band, band, local[0]);
    let below = smoothstep(-band, band, local[1]);
    let top = mix(top_left, top_right, right);
    let bottom = mix(bottom_left, bottom_right, right);
    mix(top, bottom, below)
}

impl LensField {
    pub(crate) fn of_box(shape: RoundedBox, point: [f64; 2]) -> Self {
        let (half, local) = (shape.half_size(), shape.offset_from_center(point));
        let radius = blended_radius(shape, local);
        let smoothing = lens_length(radius);
        let center = local.map(|axis| (smoothing - axis.abs()).max(0.0));
        let q = [0, 1].map(|axis| {
            local[axis].abs() + center[axis] * center[axis] / (2.0 * smoothing)
                - (half[axis] - radius)
        });
        let local_gradient =
            [0, 1].map(|axis| sign(local[axis]) * (1.0 - center[axis] / smoothing));
        let positive_weight = q.map(|q| (0.5 + 0.5 * q / smoothing).clamp(0.0, 1.0));
        let outside = [0, 1].map(|axis| {
            let weight = positive_weight[axis];
            q[axis] * weight + smoothing * weight * (1.0 - weight)
        });
        let outside_length = libm::hypot(outside[0], outside[1]);
        let edge_weight = (0.5 + 0.5 * (q[0] - q[1]) / smoothing).clamp(0.0, 1.0);
        let nearest = mix(q[1], q[0], edge_weight) + smoothing * edge_weight * (1.0 - edge_weight);
        let inside_weight = (0.5 - 0.5 * nearest / smoothing).clamp(0.0, 1.0);
        let inside = nearest * inside_weight - smoothing * inside_weight * (1.0 - inside_weight);
        let outside_gradient = if outside_length > 0.0 {
            [0, 1].map(|axis| outside[axis] * positive_weight[axis] / outside_length)
        } else {
            [0.0; 2]
        };
        let edge = [edge_weight, 1.0 - edge_weight];
        Self {
            field: ExactField {
                gradient: [0, 1].map(|axis| {
                    (outside_gradient[axis] + inside_weight * edge[axis]) * local_gradient[axis]
                }),
                distance: outside_length + inside - radius,
            },
            length: smoothing,
        }
    }

    pub(crate) fn of_contour(contour: &ContourField, point: [f64; 2], radius: f64) -> Self {
        let exact = contour.exact(point).distance;
        let length = lens_length(radius);
        let [x, y, offset, weight] = (contour.outward_segments().iter()).fold(
            [0.0; 4],
            |[x, y, offset, total], &segment| {
                let Some(outward) = segment.right_hand_normal() else {
                    return [x, y, offset, total];
                };
                let (on, start) = (segment.nearest_to(point), segment.start());
                let distance = libm::hypot(point[0] - on[0], point[1] - on[1]);
                let near = (1.0 - (distance - exact.abs()) / length).max(0.0);
                let weight = near * near;
                let line = (point[0] - start[0]) * outward[0] + (point[1] - start[1]) * outward[1];
                [
                    x + outward[0] * weight,
                    y + outward[1] * weight,
                    offset + (line.min(exact) - exact) * weight,
                    total + weight,
                ]
            },
        );
        let field = if weight > 0.0 {
            ExactField {
                gradient: [x / weight, y / weight],
                distance: offset / weight + exact,
            }
        } else {
            ExactField {
                gradient: [0.0; 2],
                distance: exact,
            }
        };
        Self { field, length }
    }

    pub(crate) fn of_union(
        first: Self,
        rest: impl IntoIterator<Item = Self>,
        blend: f64,
        extent: Self,
    ) -> Self {
        (rest.into_iter())
            .fold(first, |union, member| union.smooth_union(member, blend))
            .limited_by(extent)
    }

    fn smooth_union(self, other: Self, blend: f64) -> Self {
        let blend = blend.max(self.length.max(other.length));
        let [own, others] = self.field.union_weights(other.field, blend);
        Self {
            field: self.field.smooth_union(other.field, blend),
            length: own * self.length + others * other.length,
        }
    }

    fn limited_by(self, bounds: Self) -> Self {
        Self {
            field: smooth_intersection(self.field, bounds.field, BOX_INTERSECTION_BLEND_RADIUS),
            ..self
        }
    }
}
