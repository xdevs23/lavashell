// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{AffineTransform, LARGEST_FRAMEBUFFER_PX, VectorPoint};
use crate::scalar::{require_finite, whole_number_at_or_below};
use lavashell_enum_values::enum_with_values;
use std::f64::consts::SQRT_2;

pub const FLATTENING_TOLERANCE_PX: f64 = 0.05;

fn largest_curve_steps() -> f64 {
    let largest_second_difference = 2.0 * SQRT_2 * f64::from(LARGEST_FRAMEBUFFER_PX);
    libm::ceil(libm::sqrt(
        0.75 * largest_second_difference / FLATTENING_TOLERANCE_PX,
    ))
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum FillRule {
        NonZero,
        EvenOdd,
    }

    pub const ALL;
}

impl FillRule {
    #[must_use]
    pub const fn is_inside(self, winding: i32) -> bool {
        match self {
            Self::NonZero => winding != 0,
            Self::EvenOdd => winding % 2 != 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCommand {
    MoveTo(VectorPoint),
    LineTo(VectorPoint),
    QuadTo(VectorPoint, VectorPoint),
    CubicTo(VectorPoint, VectorPoint, VectorPoint),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathContour {
    commands: Vec<PathCommand>,
}

impl PathContour {
    #[must_use]
    pub const fn new(commands: Vec<PathCommand>) -> Self {
        Self { commands }
    }

    #[must_use]
    pub fn commands(&self) -> &[PathCommand] {
        &self.commands
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathData {
    contours: Vec<PathContour>,
}

impl PathData {
    #[must_use]
    pub const fn from_contours(contours: Vec<PathContour>) -> Self {
        Self { contours }
    }

    #[must_use]
    pub fn contours(&self) -> &[PathContour] {
        &self.contours
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlatSegment {
    start: [f64; 2],
    end: [f64; 2],
}

impl FlatSegment {
    pub fn new(start: [f64; 2], end: [f64; 2]) -> Result<Self, DrawError> {
        require_finite([start[0], start[1], end[0], end[1]])?;
        Ok(Self { start, end })
    }

    #[must_use]
    pub const fn start(self) -> [f64; 2] {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> [f64; 2] {
        self.end
    }

    pub(crate) fn y_range(self) -> (f64, f64) {
        (
            self.start[1].min(self.end[1]),
            self.start[1].max(self.end[1]),
        )
    }

    pub(crate) fn winding(self) -> i32 {
        if self.start[1] < self.end[1] { 1 } else { -1 }
    }

    pub(crate) fn intersection_y(self, other: Self) -> Option<f64> {
        let [ax, ay] = self.start;
        let [bx, by] = other.start;
        let (dax, day) = (self.end[0] - ax, self.end[1] - ay);
        let (dbx, dby) = (other.end[0] - bx, other.end[1] - by);
        let denominator = dax * dby - day * dbx;
        if denominator == 0.0 {
            return None;
        }
        let (rx, ry) = (bx - ax, by - ay);
        let t = (rx * dby - ry * dbx) / denominator;
        let u = (rx * day - ry * dax) / denominator;
        ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(ay + t * day)
    }
}

pub(crate) fn flatten_path(
    path: &PathData,
    transform: AffineTransform,
) -> Result<Vec<FlatSegment>, DrawError> {
    let point = |p: VectorPoint| transform.apply(p.x(), p.y());
    let mut segments = Vec::new();
    for contour in path.contours() {
        let mut start = None;
        let mut current = (0.0, 0.0);
        for &command in contour.commands() {
            match command {
                PathCommand::MoveTo(p) => {
                    close_contour(&mut segments, current, start)?;
                    current = point(p);
                    start = Some(current);
                }
                PathCommand::LineTo(p) => {
                    let next = point(p);
                    push_line(&mut segments, current, next)?;
                    current = next;
                }
                PathCommand::QuadTo(control, end) => {
                    let (p0, p1, p2) = (current, point(control), point(end));
                    let error = libm::hypot(p0.0 - 2.0 * p1.0 + p2.0, p0.1 - 2.0 * p1.1 + p2.1);
                    let steps = curve_steps(error / (4.0 * FLATTENING_TOLERANCE_PX))?;
                    current = push_curve(&mut segments, p0, steps, |t| {
                        let mt = 1.0 - t;
                        let (w0, w1, w2) = (mt * mt, 2.0 * mt * t, t * t);
                        (
                            w0 * p0.0 + w1 * p1.0 + w2 * p2.0,
                            w0 * p0.1 + w1 * p1.1 + w2 * p2.1,
                        )
                    })?;
                }
                PathCommand::CubicTo(first_control, second_control, end) => {
                    let (p0, p1, p2, p3) = (
                        current,
                        point(first_control),
                        point(second_control),
                        point(end),
                    );
                    let error =
                        libm::hypot(p0.0 - 2.0 * p1.0 + p2.0, p0.1 - 2.0 * p1.1 + p2.1).max(
                            libm::hypot(p1.0 - 2.0 * p2.0 + p3.0, p1.1 - 2.0 * p2.1 + p3.1),
                        );
                    let steps = curve_steps(0.75 * error / FLATTENING_TOLERANCE_PX)?;
                    current = push_curve(&mut segments, p0, steps, |t| {
                        let mt = 1.0 - t;
                        let (w0, w1, w2, w3) =
                            (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
                        (
                            w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + w3 * p3.0,
                            w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + w3 * p3.1,
                        )
                    })?;
                }
                PathCommand::Close => {
                    close_contour(&mut segments, current, start)?;
                    current = start.unwrap_or(current);
                }
            }
        }
        close_contour(&mut segments, current, start)?;
    }
    Ok(segments)
}

fn curve_steps(squared_steps: f64) -> Result<u32, DrawError> {
    let steps = libm::ceil(libm::sqrt(squared_steps.max(1.0)));
    let largest = largest_curve_steps();
    whole_number_at_or_below(steps, LARGEST_FRAMEBUFFER_PX)
        .filter(|_within_the_framebuffer| steps <= largest)
        .ok_or(DrawError::PathTooDetailed { steps, largest })
}

fn push_curve(
    segments: &mut Vec<FlatSegment>,
    from: (f64, f64),
    steps: u32,
    at: impl Fn(f64) -> (f64, f64),
) -> Result<(f64, f64), DrawError> {
    let mut previous = from;
    for step in 1..=steps {
        let next = at(f64::from(step) / f64::from(steps));
        push_line(segments, previous, next)?;
        previous = next;
    }
    Ok(previous)
}

fn close_contour(
    segments: &mut Vec<FlatSegment>,
    current: (f64, f64),
    start: Option<(f64, f64)>,
) -> Result<(), DrawError> {
    start.map_or(Ok(()), |start| push_line(segments, current, start))
}

fn push_line(
    segments: &mut Vec<FlatSegment>,
    from: (f64, f64),
    to: (f64, f64),
) -> Result<(), DrawError> {
    if from != to {
        segments.push(
            FlatSegment::new([from.0, from.1], [to.0, to.1])
                .map_err(|_not_finite| DrawError::GeometryOverflow)?,
        );
    }
    Ok(())
}
