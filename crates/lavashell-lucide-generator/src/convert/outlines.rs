// SPDX-License-Identifier: GPL-3.0-only
use super::ConvertError;
use crate::outline::{Outline, Segment};
use kurbo::{BezPath, PathEl, Point};

struct OpenOutline {
    outline: Outline,
    rounding_error: f64,
}

pub fn outlines(path: &BezPath, stroke: Option<f64>) -> Result<Vec<Outline>, ConvertError> {
    let mut outlines = Vec::new();
    let mut current: Option<OpenOutline> = None;
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(to) => {
                let start = finite(to)?;
                let started = OpenOutline {
                    outline: Outline {
                        start,
                        segments: Vec::new(),
                        closed: false,
                        stroke,
                    },
                    rounding_error: rounding_error(start),
                };
                finish(current.replace(started), &mut outlines);
            }
            PathEl::ClosePath => {
                if let Some(mut open) = current.take() {
                    open.outline.closed = true;
                    finish(Some(open), &mut outlines);
                }
            }
            PathEl::LineTo(to) => extend(&mut current, Segment::Line(finite(to)?)),
            PathEl::QuadTo(control, to) => extend(
                &mut current,
                Segment::Quadratic {
                    control: finite(control)?,
                    to: finite(to)?,
                },
            ),
            PathEl::CurveTo(first_control, second_control, to) => extend(
                &mut current,
                Segment::Cubic {
                    first_control: finite(first_control)?,
                    second_control: finite(second_control)?,
                    to: finite(to)?,
                },
            ),
        }
    }
    finish(current, &mut outlines);
    Ok(outlines)
}

fn extend(open: &mut Option<OpenOutline>, segment: Segment) {
    if let Some(open) = open {
        open.rounding_error += segment
            .points()
            .into_iter()
            .map(rounding_error)
            .sum::<f64>();
        open.outline.segments.push(segment);
    }
}

fn finish(open: Option<OpenOutline>, outlines: &mut Vec<Outline>) {
    let Some(OpenOutline {
        mut outline,
        rounding_error,
    }) = open
    else {
        return;
    };
    let returns = (outline.segments.last())
        .is_some_and(|last| last.end().distance(outline.start) <= rounding_error);
    if returns && (outline.closed || outline.segments.len() > 1) {
        if matches!(outline.segments.last(), Some(Segment::Line(_))) {
            let kept = outline.segments.len() - 1;
            outline.segments.truncate(kept);
        }
        outline.closed = true;
    }
    if !outline.segments.is_empty() {
        outlines.push(outline);
    }
}

fn rounding_error(point: Point) -> f64 {
    f64::EPSILON * point.x.abs().max(point.y.abs())
}

fn finite(point: Point) -> Result<Point, ConvertError> {
    if point.is_finite() {
        Ok(point)
    } else {
        Err(ConvertError::NotFinite)
    }
}
