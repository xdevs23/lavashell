// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::VectorPoint;
use crate::path::{PathCommand, PathContour, PathData, flatten_path};
use crate::shape::canonical::{CanonicalGeometry, validated_transformed_bounds};
use std::f64::consts::PI;
use std::sync::Arc;

#[test]
fn hull_transformed_bounds_stay_within_rounding_tolerance_of_full_segment_bounds()
-> Result<(), DrawError> {
    let p = |x: f64, y: f64| VectorPoint::new(x, y);
    let curved = PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(p(4.0, 12.0)?),
        PathCommand::CubicTo(p(4.0, 2.0)?, p(22.0, 2.0)?, p(22.0, 14.0)?),
        PathCommand::LineTo(p(14.0, 11.0)?),
        PathCommand::QuadTo(p(20.0, 22.0)?, p(8.0, 21.0)?),
        PathCommand::Close,
    ])]);
    let subdivided_box = PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(p(0.0, 0.0)?),
        PathCommand::LineTo(p(5.0, 0.0)?),
        PathCommand::LineTo(p(10.0, 0.0)?),
        PathCommand::LineTo(p(10.0, 5.0)?),
        PathCommand::LineTo(p(10.0, 10.0)?),
        PathCommand::LineTo(p(0.0, 10.0)?),
        PathCommand::Close,
    ])]);
    for path in [&curved, &subdivided_box] {
        let segments: Arc<[FlatSegment]> =
            flatten_path(path, AffineTransform::scale(2.0, 2.0)?)?.into();
        let geometry = CanonicalGeometry::from_segments(Arc::clone(&segments))?
            .ok_or(DrawError::GeometryOverflow)?;
        let hull = convex_hull_of_segments(&segments).ok_or(DrawError::GeometryOverflow)?;
        assert!(hull.len() < segments.len());
        for step in 0..360 {
            let angle = f64::from(step) * (2.0 * PI / 360.0);
            let to_device = AffineTransform::translation(32.25, 48.75)?
                .concat(AffineTransform::rotation(angle)?)?;
            let fast = geometry
                .transformed_bounds(to_device)?
                .ok_or(DrawError::GeometryOverflow)?;
            let exact = validated_transformed_bounds(&segments, to_device)?
                .ok_or(DrawError::GeometryOverflow)?;
            let max_coord = exact
                .min_x()
                .abs()
                .max(exact.max_x().abs())
                .max(exact.min_y().abs())
                .max(exact.max_y().abs());
            let tolerance = 4.0 * max_coord * f64::EPSILON;
            assert!((fast.min_x() - exact.min_x()).abs() <= tolerance);
            assert!((fast.min_y() - exact.min_y()).abs() <= tolerance);
            assert!((fast.max_x() - exact.max_x()).abs() <= tolerance);
            assert!((fast.max_y() - exact.max_y()).abs() <= tolerance);
        }
    }
    Ok(())
}

#[test]
fn hull_transformed_bounds_fall_back_on_extreme_translation_overflow_and_cancellation()
-> Result<(), DrawError> {
    let segments: Arc<[FlatSegment]> = Arc::from([
        FlatSegment::new([0.0, 0.0], [1.0, 0.0])?,
        FlatSegment::new([1.0, 0.0], [0.0, 1.0])?,
        FlatSegment::new([0.0, 1.0], [0.0, 0.0])?,
    ]);
    let geometry = CanonicalGeometry::from_segments(Arc::clone(&segments))?
        .ok_or(DrawError::GeometryOverflow)?;
    let cancelling = AffineTransform::translation(1.0e17, 1.0e17)?;
    assert_eq!(
        geometry.transformed_bounds(cancelling)?,
        validated_transformed_bounds(&segments, cancelling)?
    );
    let large_segments: Arc<[FlatSegment]> = Arc::from([
        FlatSegment::new([0.0, 0.0], [1.0e200, 0.0])?,
        FlatSegment::new([1.0e200, 0.0], [0.0, 1.0e200])?,
        FlatSegment::new([0.0, 1.0e200], [0.0, 0.0])?,
    ]);
    let large_geometry =
        CanonicalGeometry::from_segments(large_segments)?.ok_or(DrawError::GeometryOverflow)?;
    let overflowing = AffineTransform::scale(1.0e150, 1.0e150)?;
    assert!(large_geometry.transformed_bounds(overflowing).is_err());
    Ok(())
}
