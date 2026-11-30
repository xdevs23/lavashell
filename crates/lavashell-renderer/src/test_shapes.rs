// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::shape::PointsError;

pub fn star(points: u16, inner: f64) -> Result<Shape, PointsError> {
    Ok(Shape::Contour(star_polygon(points, inner)?))
}

pub fn star_polygon(points: u16, inner: f64) -> Result<Polygon, PointsError> {
    polygon((0..points).map(|i| {
        let angle = std::f64::consts::TAU * f64::from(i) / f64::from(points);
        let radius = if i % 2 == 0 { 50.0 } else { inner };
        Point::new(
            Dp::new(100.0 + radius * 1.6 * angle.cos()),
            Dp::new(60.0 + radius * angle.sin()),
        )
    }))
}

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
