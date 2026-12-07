// SPDX-License-Identifier: GPL-3.0-only
use super::{ExactField, narrowed};
use crate::DrawError;
use crate::geometry::{AffineTransform, VectorPoint};
use crate::path::{FlatSegment, PathData, flatten_path};

const PROBE_STEP_PER_EDGE_LENGTH: f64 = 1e-6;

#[derive(Clone, Debug, PartialEq)]
pub struct ContourField {
    outward_segments: Vec<FlatSegment>,
    bounds: [[f64; 2]; 2],
}

struct Nearest {
    offset: [f64; 2],
    distance: f64,
    inside: bool,
}

fn crosses_ray_to_the_right(point: [f64; 2], [ax, ay, bx, by]: [f64; 4]) -> bool {
    (ay > point[1]) != (by > point[1]) && point[0] < ax + (point[1] - ay) * (bx - ax) / (by - ay)
}

const fn ends(segment: FlatSegment) -> [f64; 4] {
    let ([ax, ay], [bx, by]) = (segment.start(), segment.end());
    [ax, ay, bx, by]
}

fn lies_inside(point: [f64; 2], segments: &[FlatSegment]) -> bool {
    (segments.iter()).fold(false, |inside, &segment| {
        inside != crosses_ray_to_the_right(point, ends(segment))
    })
}

fn turned_outward(segments: &[FlatSegment]) -> Vec<FlatSegment> {
    (segments.iter())
        .map(|&segment| {
            let [ax, ay, bx, by] = ends(segment);
            let step = libm::hypot(bx - ax, by - ay) * PROBE_STEP_PER_EDGE_LENGTH;
            let probes_inside = segment.right_hand_normal().is_some_and(|normal| {
                let middle = [f64::midpoint(ax, bx), f64::midpoint(ay, by)];
                let probe = [0, 1].map(|axis| middle[axis] + normal[axis] * step);
                lies_inside(probe, segments)
            });
            if probes_inside {
                segment.reversed()
            } else {
                segment
            }
        })
        .collect()
}

impl ContourField {
    #[must_use]
    pub fn new(points: &[VectorPoint]) -> Self {
        let following = points.iter().skip(1).chain(points.first());
        let segments = (points.iter().zip(following))
            .map(|(&start, &end)| FlatSegment::between(start, end))
            .collect::<Vec<_>>();
        Self::of_outward_segments(turned_outward(&segments))
    }

    pub fn of_even_odd_path(path: &PathData) -> Result<Self, DrawError> {
        let segments = flatten_path(path, AffineTransform::IDENTITY)?;
        Ok(Self::of_outward_segments(turned_outward(&segments)))
    }

    #[must_use]
    pub fn of_outward_segments(outward_segments: Vec<FlatSegment>) -> Self {
        let bounds = (outward_segments.iter())
            .flat_map(|segment| [segment.start(), segment.end()])
            .fold(
                [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]],
                |[min, max], point| {
                    [
                        [0, 1].map(|axis| min[axis].min(point[axis])),
                        [0, 1].map(|axis| max[axis].max(point[axis])),
                    ]
                },
            );
        Self {
            outward_segments,
            bounds,
        }
    }

    pub(super) fn narrowed(&self) -> Result<Self, DrawError> {
        let segments = (self.outward_segments.iter())
            .map(|segment| FlatSegment::new(narrowed(segment.start())?, narrowed(segment.end())?))
            .collect::<Result<_, DrawError>>()?;
        Ok(Self::of_outward_segments(segments))
    }

    #[must_use]
    pub fn outward_segments(&self) -> &[FlatSegment] {
        &self.outward_segments
    }

    pub(super) const fn bounds(&self) -> [[f64; 2]; 2] {
        self.bounds
    }

    #[must_use]
    pub fn exact(&self, point: [f64; 2]) -> ExactField {
        let outside = Nearest {
            offset: [0.0; 2],
            distance: f64::INFINITY,
            inside: false,
        };
        let nearest = (self.outward_segments.iter()).fold(outside, |nearest, &segment| {
            let on = segment.nearest_to(point);
            let offset = [point[0] - on[0], point[1] - on[1]];
            let distance = libm::hypot(offset[0], offset[1]);
            let inside = nearest.inside != crosses_ray_to_the_right(point, ends(segment));
            if distance < nearest.distance {
                Nearest {
                    offset,
                    distance,
                    inside,
                }
            } else {
                Nearest { inside, ..nearest }
            }
        });
        let side = if nearest.inside { -1.0 } else { 1.0 };
        ExactField {
            gradient: if nearest.distance > 0.0 {
                nearest.offset.map(|axis| side * axis / nearest.distance)
            } else {
                [0.0; 2]
            },
            distance: side * nearest.distance,
        }
    }
}
