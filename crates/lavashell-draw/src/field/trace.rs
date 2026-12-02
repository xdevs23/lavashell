// SPDX-License-Identifier: GPL-3.0-only
use super::{ExactField, UnionField};
use crate::DrawError;
use crate::geometry::{PixelExtent, VectorPoint};
use crate::path::{FLATTENING_TOLERANCE_PX, PathCommand, PathContour, PathData};
use crate::scalar::{NonNegativeScalar, PositiveScalar, whole_number_at_or_below};
use arc::{LevelPoint, arc_bound};

mod arc;
mod cells;
mod simplification;

#[cfg(test)]
mod tests;

const BISECTION_STEPS_PER_TOLERANCE: f64 = 16.0;
const SIMPLIFICATION_SHARE_OF_TOLERANCE: f64 = 0.2;
const QUARTERS_OF_A_CHORD: [f64; 2] = [0.25, 0.75];

#[derive(Clone, Copy, Debug)]
struct Sample {
    point: [f64; 2],
    distance: f64,
}

impl Sample {
    fn is_inside(self) -> bool {
        self.distance < 0.0
    }
}

struct ZeroLevel<'f> {
    field: &'f UnionField,
    origin: [f64; 2],
    cell: f64,
    resolution: f64,
    refinement: f64,
    simplification: f64,
}

fn length_between(from: [f64; 2], to: [f64; 2]) -> f64 {
    libm::hypot(to[0] - from[0], to[1] - from[1])
}

fn middle_of(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    [0, 1].map(|axis| f64::midpoint(from[axis], to[axis]))
}

fn point_between(from: [f64; 2], to: [f64; 2], share: f64) -> [f64; 2] {
    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * share)
}

pub(super) fn zero_level(field: &UnionField, pixel: PositiveScalar) -> Result<PathData, DrawError> {
    let (level, grid) = ZeroLevel::covering(field, pixel)?;
    let (vertices, next) = level.crossings(grid);
    let contours = (loops_through(&vertices, &next).iter())
        .map(|vertices| level.outline_through(vertices))
        .collect::<Result<_, _>>()?;
    Ok(PathData::from_contours(contours))
}

fn loops_through(vertices: &[[f64; 2]], next: &[usize]) -> Vec<Vec<[f64; 2]>> {
    let mut visited = vec![false; vertices.len()];
    let mut loops = Vec::new();
    for start in 0..vertices.len() {
        let mut loop_vertices = Vec::new();
        let mut vertex = start;
        while !visited[vertex] {
            visited[vertex] = true;
            loop_vertices.push(vertices[vertex]);
            vertex = next[vertex];
        }
        if !loop_vertices.is_empty() {
            loops.push(loop_vertices);
        }
    }
    loops
}

impl<'f> ZeroLevel<'f> {
    fn covering(
        field: &'f UnionField,
        pixel: PositiveScalar,
    ) -> Result<(Self, PixelExtent), DrawError> {
        let cell = pixel.get();
        let area = field.extent.grown(NonNegativeScalar::new(2.0 * cell)?)?;
        let cells = |length: f64| {
            whole_number_at_or_below(libm::ceil(length / cell), u32::MAX)
                .ok_or(DrawError::GeometryOverflow)
        };
        let grid = PixelExtent::new(cells(area.width())?, cells(area.height())?)?;
        let tolerance = FLATTENING_TOLERANCE_PX * cell;
        let simplification = tolerance * SIMPLIFICATION_SHARE_OF_TOLERANCE;
        let level = Self {
            field,
            origin: [area.min_x(), area.min_y()],
            cell,
            resolution: tolerance / BISECTION_STEPS_PER_TOLERANCE,
            refinement: tolerance - simplification,
            simplification,
        };
        Ok((level, grid))
    }

    fn grid_point(&self, column: u32, row: u32) -> [f64; 2] {
        [
            self.origin[0] + f64::from(column) * self.cell,
            self.origin[1] + f64::from(row) * self.cell,
        ]
    }

    fn sample(&self, point: [f64; 2]) -> Sample {
        Sample {
            point,
            distance: self.field.distance(point),
        }
    }

    fn is_inside(&self, point: [f64; 2]) -> bool {
        self.sample(point).is_inside()
    }

    fn crossing_between(&self, near: Sample, far: Sample) -> [f64; 2] {
        let inside = near.is_inside();
        let estimate = (near.distance / (near.distance - far.distance)).clamp(0.0, 1.0);
        let spread = self.resolution * 0.25 / length_between(near.point, far.point);
        let mut bracket = [near.point, far.point];
        for share in [estimate - spread, estimate + spread] {
            let probe = point_between(near.point, far.point, share.clamp(0.0, 1.0));
            if self.is_inside(probe) == inside {
                bracket[0] = probe;
            } else {
                bracket[1] = probe;
                break;
            }
        }
        let [mut near, mut far] = bracket;
        while length_between(near, far) > self.resolution {
            let middle = middle_of(near, far);
            if self.is_inside(middle) == inside {
                near = middle;
            } else {
                far = middle;
            }
        }
        middle_of(near, far)
    }

    fn level_point(&self, point: [f64; 2]) -> LevelPoint {
        LevelPoint {
            point,
            gradient: self.field.exact(point).gradient,
        }
    }

    fn level_along(&self, from: Sample, toward: [f64; 2], reach: f64) -> Option<[f64; 2]> {
        let along = |step: f64| [0, 1].map(|axis| from.point[axis] + toward[axis] * step);
        let mut before = from;
        let mut step = from.distance.abs().max(self.resolution).min(reach);
        loop {
            let probe = self.sample(along(step));
            if probe.is_inside() != before.is_inside() {
                return Some(self.crossing_between(before, probe));
            }
            if step >= reach {
                return None;
            }
            before = probe;
            step = (step * 2.0).min(reach);
        }
    }

    fn level_down_gradient(&self, from: Sample, reach: f64) -> Option<[f64; 2]> {
        let ExactField { gradient, .. } = self.field.exact(from.point);
        let length = libm::hypot(gradient[0], gradient[1]);
        (length > 0.0)
            .then(|| [0, 1].map(|axis| -gradient[axis] / length * from.distance.signum()))
            .and_then(|toward| self.level_along(from, toward, reach))
    }

    fn refine(&self, start: LevelPoint, end: LevelPoint, points: &mut Vec<[f64; 2]>) {
        let chord = length_between(start.point, end.point);
        if chord <= self.refinement {
            return;
        }
        let middle = self.sample(middle_of(start.point, end.point));
        let bound = arc_bound(start, end);
        let near_level = |share: f64| {
            let point = point_between(start.point, end.point, share);
            self.field.distance(point).abs() <= self.refinement
        };
        if bound.farthest <= self.refinement
            && middle.distance.abs() <= self.refinement
            && QUARTERS_OF_A_CHORD.into_iter().all(near_level)
        {
            return;
        }
        let Some(on_level) = (bound.bulging_toward)
            .and_then(|toward| self.level_along(middle, toward, bound.farthest))
            .or_else(|| self.level_down_gradient(middle, chord * 0.5))
        else {
            return;
        };
        let on_level = self.level_point(on_level);
        self.refine(start, on_level, points);
        points.push(on_level.point);
        self.refine(on_level, end, points);
    }

    fn refined_through(&self, vertices: &[[f64; 2]]) -> Result<Vec<VectorPoint>, DrawError> {
        let level_points: Vec<LevelPoint> = (vertices.iter())
            .map(|&vertex| self.level_point(vertex))
            .collect();
        let ends = level_points.iter().skip(1).chain(level_points.first());
        let mut points = Vec::new();
        for (&start, &end) in level_points.iter().zip(ends) {
            points.push(start.point);
            self.refine(start, end, &mut points);
        }
        (points.into_iter())
            .map(|[x, y]| VectorPoint::new(x, y).map_err(DrawError::from))
            .collect()
    }

    fn outline_through(&self, vertices: &[[f64; 2]]) -> Result<PathContour, DrawError> {
        let points =
            simplification::simplified(&self.refined_through(vertices)?, self.simplification);
        let mut commands: Vec<PathCommand> = (points.into_iter().enumerate())
            .map(|(index, point)| {
                if index == 0 {
                    PathCommand::MoveTo(point)
                } else {
                    PathCommand::LineTo(point)
                }
            })
            .collect();
        commands.push(PathCommand::Close);
        Ok(PathContour::new(commands))
    }
}
