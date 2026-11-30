// SPDX-License-Identifier: GPL-3.0-only
use super::{Stroke, StrokeCap, StrokeJoin};
use crate::DrawError;
use crate::color::WorkingColor;
use crate::coverage::PixelCoverage;
use crate::geometry::VectorPoint;
use crate::paint::Paint;
use crate::path::{FillRule, PathCommand, PathContour, PathData};
use crate::primitive::{LoweringScope, PathCache, PrimitiveOp};
use crate::scalar::PositiveScalar;
use crate::scene::PrimitiveCommand;
use crate::shape::ShapeArena;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum StrokeTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the command lowered to nothing")]
    NothingLowered,
}

fn polyline(points: &[(f64, f64)], closed: bool) -> Result<Arc<PathData>, DrawError> {
    let mut commands = Vec::new();
    for (index, &(x, y)) in points.iter().enumerate() {
        let point = VectorPoint::new(x, y)?;
        commands.push(if index == 0 {
            PathCommand::MoveTo(point)
        } else {
            PathCommand::LineTo(point)
        });
    }
    if closed {
        commands.push(PathCommand::Close);
    }
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        commands,
    )])))
}

fn coverage_of(command: &PrimitiveCommand) -> Result<PixelCoverage, StrokeTestFailure> {
    let mut shapes = ShapeArena::default();
    let op = PrimitiveOp::lower(
        command,
        LoweringScope::ROOT,
        &mut shapes,
        &mut PathCache::default(),
    )?
    .ok_or(StrokeTestFailure::NothingLowered)?;
    Ok(PixelCoverage::of_primitive(&op, &shapes))
}

#[test]
fn stroked_polyline_with_miter_join_and_square_caps_covers_the_polygon_it_sweeps()
-> Result<(), StrokeTestFailure> {
    let paint = Paint::solid(WorkingColor::TRANSPARENT);
    let stroked = coverage_of(&PrimitiveCommand::StrokePath {
        path: polyline(&[(2.0, 2.0), (10.0, 2.0), (10.0, 10.0)], false)?,
        stroke: Stroke {
            width: PositiveScalar::new(2.0)?,
            join: StrokeJoin::Miter {
                limit: PositiveScalar::new(4.0)?,
            },
            cap: StrokeCap::Square,
        },
        paint: paint.clone(),
    })?;
    let swept = coverage_of(&PrimitiveCommand::FillPath {
        path: polyline(
            &[
                (1.0, 1.0),
                (11.0, 1.0),
                (11.0, 11.0),
                (9.0, 11.0),
                (9.0, 3.0),
                (1.0, 3.0),
            ],
            true,
        )?,
        rule: FillRule::NonZero,
        paint,
    })?;
    for y in 0..14 {
        let (stroked_row, swept_row) = (stroked.row(y), swept.row(y));
        for x in 0..14 {
            let (stroked, swept) = (stroked_row.at(x), swept_row.at(x));
            assert!(
                (stroked - swept).abs() < 1e-9,
                "({x}, {y}): {stroked} != {swept}"
            );
        }
    }
    Ok(())
}
