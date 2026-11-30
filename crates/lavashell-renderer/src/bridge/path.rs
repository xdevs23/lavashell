// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use super::brush::paint;
use super::geometry::point;
use lavashell_core::prelude::{Brush, Dp, Point};
use lavashell_core::scene::Segment;
use lavashell_draw::{
    DrawError, FillRule, LeafDraft, PathCommand, PathContour, PathData, PositiveScalar, Stroke,
    StrokeCap, StrokeJoin,
};
use std::sync::Arc;

pub(super) fn record(
    start: Point,
    segments: &[Segment],
    closed: bool,
    brush: &Brush,
    stroke: Option<Dp>,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let path = Arc::new(path_data(start, segments, closed)?);
    let Some(paint) = paint(brush)? else {
        return Ok(());
    };
    match stroke {
        None => leaf.fill_path(path, FillRule::NonZero, paint),
        Some(width) if width == Dp::ZERO => {}
        Some(width) => leaf.stroke_path(
            path,
            Stroke {
                width: PositiveScalar::new(width.get())?,
                join: StrokeJoin::Round,
                cap: StrokeCap::Round,
            },
            paint,
        ),
    }
    Ok(())
}

fn path_data(start: Point, segments: &[Segment], closed: bool) -> Result<PathData, DrawError> {
    let mut commands = vec![PathCommand::MoveTo(point(start)?)];
    for segment in segments {
        commands.push(match *segment {
            Segment::Line(to) => PathCommand::LineTo(point(to)?),
            Segment::Quadratic { control, to } => PathCommand::QuadTo(point(control)?, point(to)?),
            Segment::Cubic {
                first_control,
                second_control,
                to,
            } => PathCommand::CubicTo(point(first_control)?, point(second_control)?, point(to)?),
        });
    }
    if closed {
        commands.push(PathCommand::Close);
    }
    Ok(PathData::from_contours(vec![PathContour::new(commands)]))
}
