// SPDX-License-Identifier: GPL-3.0-only
use super::ExactField;
use crate::DrawError;
use crate::geometry::{PixelExtent, PixelRect, VectorPoint};
use crate::path::{FLATTENING_TOLERANCE_PX, PathCommand, PathContour, PathData};
use crate::scalar::{NonNegativeScalar, PositiveScalar, whole_number_at_or_below};
use std::collections::HashMap;

const BISECTION_STEPS_PER_TOLERANCE: f64 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum GridEdge {
    Across { column: u32, row: u32 },
    Down { column: u32, row: u32 },
}

#[derive(Clone, Copy)]
struct Crossing {
    vertex: usize,
    entering: bool,
}

struct ZeroLevel<Field> {
    field: Field,
    origin: [f64; 2],
    cell: f64,
    tolerance: f64,
}

fn length_between(from: [f64; 2], to: [f64; 2]) -> f64 {
    libm::hypot(to[0] - from[0], to[1] - from[1])
}

fn middle_of(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    [0, 1].map(|axis| f64::midpoint(from[axis], to[axis]))
}

pub(super) fn zero_level(
    bounds: PixelRect,
    pixel: PositiveScalar,
    field: impl Fn([f64; 2]) -> ExactField,
) -> Result<PathData, DrawError> {
    let cell = pixel.get();
    let area = bounds.grown(NonNegativeScalar::new(2.0 * cell)?)?;
    let cells = |length: f64| {
        whole_number_at_or_below(libm::ceil(length / cell), u32::MAX)
            .ok_or(DrawError::GeometryOverflow)
    };
    let grid = PixelExtent::new(cells(area.width())?, cells(area.height())?)?;
    let level = ZeroLevel {
        field,
        origin: [area.min_x(), area.min_y()],
        cell,
        tolerance: FLATTENING_TOLERANCE_PX * cell,
    };
    let (vertices, next) = level.crossings(grid);
    let mut visited = vec![false; vertices.len()];
    let mut contours = Vec::new();
    for start in 0..vertices.len() {
        let mut loop_vertices = Vec::new();
        let mut vertex = start;
        while !visited[vertex] {
            visited[vertex] = true;
            loop_vertices.push(vertices[vertex]);
            vertex = next[vertex];
        }
        if !loop_vertices.is_empty() {
            contours.push(level.refined_contour(&loop_vertices)?);
        }
    }
    Ok(PathData::from_contours(contours))
}

impl<Field: Fn([f64; 2]) -> ExactField> ZeroLevel<Field> {
    fn grid_point(&self, column: u32, row: u32) -> [f64; 2] {
        [
            self.origin[0] + f64::from(column) * self.cell,
            self.origin[1] + f64::from(row) * self.cell,
        ]
    }

    fn is_inside(&self, point: [f64; 2]) -> bool {
        (self.field)(point).distance < 0.0
    }

    fn crossing_between(&self, mut near: [f64; 2], mut far: [f64; 2]) -> [f64; 2] {
        let near_inside = self.is_inside(near);
        while length_between(near, far) > self.tolerance / BISECTION_STEPS_PER_TOLERANCE {
            let middle = middle_of(near, far);
            if self.is_inside(middle) == near_inside {
                near = middle;
            } else {
                far = middle;
            }
        }
        middle_of(near, far)
    }

    fn corners_inside_on_row(&self, row: u32, columns: u32) -> impl Iterator<Item = bool> {
        (0..=columns).scan((0, false), move |(settled, inside), column| {
            if *settled == 0 {
                let distance = (self.field)(self.grid_point(column, row)).distance;
                *inside = distance < 0.0;
                *settled = self.corners_settled_by(distance);
            } else {
                *settled -= 1;
            }
            Some(*inside)
        })
    }

    fn corners_settled_by(&self, distance: f64) -> u32 {
        let within_half_the_distance =
            (distance.abs() * 0.5 / self.cell).clamp(0.0, f64::from(u32::MAX));
        whole_number_at_or_below(within_half_the_distance, u32::MAX).unwrap_or(0)
    }

    fn crossings(&self, grid: PixelExtent) -> (Vec<[f64; 2]>, Vec<usize>) {
        let columns = grid.width();
        let inside: Vec<bool> = (0..=grid.height())
            .flat_map(|row| self.corners_inside_on_row(row, columns))
            .collect();
        let corner_inside = |(column, row): (u32, u32)| {
            let index = u64::from(row) * u64::from(columns + 1) + u64::from(column);
            usize::try_from(index).is_ok_and(|index| inside[index])
        };
        let mut vertices = Vec::new();
        let mut on_edge = HashMap::new();
        let mut links = Vec::new();
        for row in 0..grid.height() {
            for column in 0..columns {
                let corners = [
                    (column, row),
                    (column + 1, row),
                    (column + 1, row + 1),
                    (column, row + 1),
                ];
                let walk = [
                    (0, 1, GridEdge::Across { column, row }),
                    (
                        1,
                        2,
                        GridEdge::Down {
                            column: column + 1,
                            row,
                        },
                    ),
                    (
                        2,
                        3,
                        GridEdge::Across {
                            column,
                            row: row + 1,
                        },
                    ),
                    (3, 0, GridEdge::Down { column, row }),
                ];
                let crossings: Vec<Crossing> = (walk.into_iter())
                    .filter(|&(from, to, _)| {
                        corner_inside(corners[from]) != corner_inside(corners[to])
                    })
                    .map(|(from, to, edge)| {
                        let vertex = *on_edge.entry(edge).or_insert_with(|| {
                            let [(from_column, from_row), (to_column, to_row)] =
                                [corners[from], corners[to]];
                            vertices.push(self.crossing_between(
                                self.grid_point(from_column, from_row),
                                self.grid_point(to_column, to_row),
                            ));
                            vertices.len() - 1
                        });
                        Crossing {
                            vertex,
                            entering: corner_inside(corners[to]),
                        }
                    })
                    .collect();
                let count = crossings.len();
                let centre_inside = count == 4
                    && self.is_inside(
                        self.grid_point(column, row)
                            .map(|axis| axis + self.cell * 0.5),
                    );
                for (index, leaving) in crossings.iter().enumerate() {
                    if !leaving.entering {
                        let partner = if centre_inside {
                            (index + 1) % count
                        } else {
                            (index + count - 1) % count
                        };
                        links.push((leaving.vertex, crossings[partner].vertex));
                    }
                }
            }
        }
        links.sort_unstable();
        (
            vertices,
            links.into_iter().map(|(_, entering)| entering).collect(),
        )
    }

    fn onto_zero_level(&self, point: [f64; 2], reach: f64) -> Option<[f64; 2]> {
        let ExactField { gradient, distance } = (self.field)(point);
        let length = libm::hypot(gradient[0], gradient[1]);
        if length == 0.0 {
            return None;
        }
        let toward = [0, 1].map(|axis| -gradient[axis] / length * distance.signum());
        let start_inside = self.is_inside(point);
        let along = |step: f64| [0, 1].map(|axis| point[axis] + toward[axis] * step);
        let mut step = distance.abs().min(reach);
        while self.is_inside(along(step)) == start_inside {
            if step >= reach {
                return None;
            }
            step = (step * 2.0).min(reach);
        }
        Some(self.crossing_between(point, along(step)))
    }

    fn refine(&self, start: [f64; 2], end: [f64; 2], points: &mut Vec<[f64; 2]>) {
        let chord = length_between(start, end);
        if chord <= self.tolerance {
            return;
        }
        let middle = middle_of(start, end);
        let Some(on_level) = self.onto_zero_level(middle, chord * 0.5) else {
            return;
        };
        if length_between(middle, on_level) <= self.tolerance {
            return;
        }
        self.refine(start, on_level, points);
        points.push(on_level);
        self.refine(on_level, end, points);
    }

    fn refined_contour(&self, vertices: &[[f64; 2]]) -> Result<PathContour, DrawError> {
        let ends = vertices.iter().skip(1).chain(vertices.first());
        let mut points = Vec::new();
        for (&start, &end) in vertices.iter().zip(ends) {
            points.push(start);
            self.refine(start, end, &mut points);
        }
        let mut commands = (points.iter().enumerate())
            .map(|(index, &[x, y])| {
                let point = VectorPoint::new(x, y)?;
                Ok(if index == 0 {
                    PathCommand::MoveTo(point)
                } else {
                    PathCommand::LineTo(point)
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        commands.push(PathCommand::Close);
        Ok(PathContour::new(commands))
    }
}
