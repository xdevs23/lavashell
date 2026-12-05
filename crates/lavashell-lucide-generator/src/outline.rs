// SPDX-License-Identifier: GPL-3.0-only
use kurbo::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, PartialEq)]
pub struct Converted {
    pub grid: GridSize,
    pub paths: Vec<Outline>,
}

#[derive(Debug, PartialEq)]
pub struct Outline {
    pub start: Point,
    pub segments: Vec<Segment>,
    pub closed: bool,
    pub stroke: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Line(Point),
    Quadratic {
        control: Point,
        to: Point,
    },
    Cubic {
        first_control: Point,
        second_control: Point,
        to: Point,
    },
}

impl Segment {
    pub fn end(self) -> Point {
        match self {
            Self::Line(to) | Self::Quadratic { to, .. } | Self::Cubic { to, .. } => to,
        }
    }

    pub fn points(self) -> Vec<Point> {
        match self {
            Self::Line(to) => vec![to],
            Self::Quadratic { control, to } => vec![control, to],
            Self::Cubic {
                first_control,
                second_control,
                to,
            } => vec![first_control, second_control, to],
        }
    }
}
