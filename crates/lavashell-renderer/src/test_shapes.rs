// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::shape::PointsError;

pub fn ellipse(points: u16, bounds: Rect) -> Result<Shape, PointsError> {
    let outline = polygon((0..points).map(|i| {
        let angle = std::f64::consts::TAU * f64::from(i) / f64::from(points);
        Point::new(
            bounds.x + bounds.width / 2.0 * (1.0 + angle.cos()),
            bounds.y + bounds.height / 2.0 * (1.0 + angle.sin()),
        )
    }))?;
    Ok(Shape::Contour(outline))
}

fn polygon(points: impl Iterator<Item = Point>) -> Result<Polygon, PointsError> {
    Polygon::new(points.collect::<Vec<_>>())
}

pub fn union(
    members: impl IntoIterator<Item = UnionMember>,
    spacing: Dp,
) -> Result<Shape, TestError> {
    Shape::union(members, NonNegativeDp::saturating(spacing)?).ok_or(TestError::NoMembers)
}
