// SPDX-License-Identifier: GPL-3.0-only
use super::{ContourField, FieldMember, RoundedBox, UnionField};
use crate::DrawError;
use crate::geometry::{CornerRadii, RoundedRect};
use crate::geometry::{PixelRect, VectorPoint};
use crate::path::{FLATTENING_TOLERANCE_PX, PathCommand, PathContour, PathData};
use crate::scalar::NonNegativeScalar;
use crate::scalar::PositiveScalar;

fn rounded(x: f64, y: f64, width: f64, height: f64, radius: f64) -> Result<RoundedBox, DrawError> {
    RoundedBox::of(&RoundedRect::new(
        PixelRect::from_origin_size(x, y, width, height)?,
        CornerRadii::uniform(radius)?,
    ))
}

fn contour(points: &[[f64; 2]]) -> Result<ContourField, DrawError> {
    let points = (points.iter())
        .map(|&[x, y]| VectorPoint::new(x, y))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ContourField::new(&points))
}

fn union_of(first: RoundedBox, rest: &[RoundedBox], spacing: f64) -> Result<UnionField, DrawError> {
    let bounds = |shape: &RoundedBox| {
        let ([x, y], [width, height]) = (shape.origin(), shape.size());
        PixelRect::from_origin_size(x, y, width, height)
    };
    let extent = (rest.iter()).try_fold(bounds(&first)?, |extent, member| {
        Ok::<_, DrawError>(extent.union(bounds(member)?))
    })?;
    Ok(UnionField::new(
        FieldMember::Rounded(first),
        rest.iter().copied().map(FieldMember::Rounded).collect(),
        NonNegativeScalar::new(spacing)?,
        extent,
    ))
}

fn traced(union: &UnionField, pixel: f64) -> Result<PathData, DrawError> {
    union.zero_level(PositiveScalar::new(pixel)?)
}

fn outline_points(path: &PathData) -> Vec<Vec<[f64; 2]>> {
    (path.contours().iter())
        .map(|contour| {
            (contour.commands().iter())
                .filter_map(|command| match command {
                    PathCommand::MoveTo(point) | PathCommand::LineTo(point) => {
                        Some([point.x(), point.y()])
                    }
                    PathCommand::QuadTo(..) | PathCommand::CubicTo(..) | PathCommand::Close => None,
                })
                .collect()
        })
        .collect()
}

fn largest_distance_along(union: &UnionField, path: &PathData) -> f64 {
    let samples = 16;
    outline_points(path)
        .iter()
        .flat_map(|points| {
            let ends = points.iter().skip(1).chain(points.first());
            points.iter().zip(ends).flat_map(move |(start, end)| {
                (0..samples).map(move |step| {
                    let share = f64::from(step) / f64::from(samples);
                    [0, 1].map(|axis| start[axis] + (end[axis] - start[axis]) * share)
                })
            })
        })
        .map(|point| union.exact(point).distance.abs())
        .fold(0.0, f64::max)
}

#[test]
fn a_traced_outline_stays_within_the_flattening_tolerance_of_the_zero_level()
-> Result<(), DrawError> {
    for (radius, pixel) in [(8.0, 1.0), (0.0, 1.0), (3.0, 0.25), (12.0, 2.0)] {
        let union = union_of(rounded(10.0, 12.0, 40.0, 30.0, radius)?, &[], 0.0)?;
        let path = traced(&union, pixel)?;
        assert_eq!(path.contours().len(), 1, "radius {radius}");
        let largest = largest_distance_along(&union, &path);
        assert!(
            largest <= FLATTENING_TOLERANCE_PX * pixel,
            "radius {radius}, pixel {pixel}: {largest}"
        );
    }
    Ok(())
}

#[test]
fn members_apart_by_more_than_the_spacing_trace_apart_and_fuse_closer() -> Result<(), DrawError> {
    let pair = |gap: f64| {
        union_of(
            rounded(0.0, 0.0, 30.0, 20.0, 10.0)?,
            &[rounded(30.0 + gap, 0.0, 30.0, 20.0, 10.0)?],
            12.0,
        )
    };
    assert_eq!(traced(&pair(16.0)?, 1.0)?.contours().len(), 2);
    let fused = pair(6.0)?;
    let path = traced(&fused, 1.0)?;
    assert_eq!(path.contours().len(), 1);
    assert!(fused.exact([33.0, 10.0]).distance < 0.0);
    assert!(largest_distance_along(&fused, &path) <= FLATTENING_TOLERANCE_PX);
    Ok(())
}

#[test]
fn members_around_a_gap_trace_an_outline_with_a_hole() -> Result<(), DrawError> {
    let ring = union_of(
        rounded(0.0, 0.0, 60.0, 10.0, 0.0)?,
        &[
            rounded(0.0, 50.0, 60.0, 10.0, 0.0)?,
            rounded(0.0, 0.0, 10.0, 60.0, 0.0)?,
            rounded(50.0, 0.0, 10.0, 60.0, 0.0)?,
        ],
        0.0,
    )?;
    let path = traced(&ring, 1.0)?;
    assert_eq!(path.contours().len(), 2);
    assert!(ring.exact([30.0, 30.0]).distance > 0.0);
    assert!(largest_distance_along(&ring, &path) <= FLATTENING_TOLERANCE_PX);
    Ok(())
}

#[test]
fn a_contour_field_is_the_signed_distance_to_its_nearest_edge() -> Result<(), DrawError> {
    let square = contour(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]])?;
    assert_eq!(square.exact([5.0, 2.0]).distance, -2.0);
    assert_eq!(square.exact([5.0, 2.0]).gradient, [0.0, -1.0]);
    assert_eq!(square.exact([13.0, 14.0]).distance, 5.0);
    assert_eq!(square.exact([13.0, 14.0]).gradient, [0.6, 0.8]);
    Ok(())
}

#[test]
fn a_hollow_member_is_outside_inside_its_hole() -> Result<(), DrawError> {
    let frame = FieldMember::Hollow {
        outer: rounded(0.0, 0.0, 20.0, 20.0, 0.0)?,
        hole: rounded(5.0, 5.0, 10.0, 10.0, 0.0)?,
    };
    assert_eq!(frame.exact([10.0, 10.0]).distance, 5.0);
    assert_eq!(frame.exact([2.0, 10.0]).distance, -2.0);
    assert_eq!(frame.exact([25.0, 10.0]).distance, 5.0);
    Ok(())
}

fn square_path(min: f64, max: f64) -> Result<PathContour, DrawError> {
    Ok(PathContour::new(vec![
        PathCommand::MoveTo(VectorPoint::new(min, min)?),
        PathCommand::LineTo(VectorPoint::new(max, min)?),
        PathCommand::LineTo(VectorPoint::new(max, max)?),
        PathCommand::LineTo(VectorPoint::new(min, max)?),
        PathCommand::Close,
    ]))
}

#[test]
fn outward_segments_face_away_from_the_inside() -> Result<(), DrawError> {
    let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let reversed: Vec<_> = square.iter().rev().copied().collect();
    let framed = PathData::from_contours(vec![square_path(0.0, 30.0)?, square_path(10.0, 20.0)?]);
    for field in [
        contour(&square)?,
        contour(&reversed)?,
        ContourField::of_even_odd_path(&framed)?,
    ] {
        for segment in field.outward_segments() {
            let ([ax, ay], [bx, by]) = (segment.start(), segment.end());
            let length = libm::hypot(bx - ax, by - ay);
            let outward = [(by - ay) / length, (ax - bx) / length];
            let beside = [
                f64::midpoint(ax, bx) + outward[0] * 0.5,
                f64::midpoint(ay, by) + outward[1] * 0.5,
            ];
            assert!(field.exact(beside).distance > 0.0, "{:?}", [ax, ay, bx, by]);
        }
    }
    Ok(())
}

#[test]
fn a_contour_nested_in_one_running_the_same_way_reads_as_a_hole_under_even_odd()
-> Result<(), DrawError> {
    let framed = PathData::from_contours(vec![square_path(0.0, 30.0)?, square_path(10.0, 20.0)?]);
    let field = ContourField::of_even_odd_path(&framed)?;
    assert_eq!(field.exact([15.0, 12.0]).distance, 2.0);
    assert_eq!(field.exact([5.0, 15.0]).distance, -5.0);
    Ok(())
}

#[test]
fn a_trace_needing_more_cells_than_a_grid_counts_fails_as_beyond_the_geometry()
-> Result<(), DrawError> {
    let wider_than_a_grid_of_pixels = union_of(rounded(0.0, 0.0, 1e10, 1.0, 0.0)?, &[], 0.0)?;
    assert!(matches!(
        traced(&wider_than_a_grid_of_pixels, 1.0),
        Err(DrawError::GeometryOverflow)
    ));
    Ok(())
}

#[test]
fn a_field_box_refuses_an_elliptical_corner() -> Result<(), DrawError> {
    let corner = crate::geometry::CornerRadius::elliptical(4.0, 2.0)?;
    let oval_corners = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 20.0, 20.0)?,
        CornerRadii::all(corner),
    );
    assert!(matches!(
        RoundedBox::of(&oval_corners),
        Err(DrawError::EllipticalFieldCorner { x: 4.0, y: 2.0 })
    ));
    Ok(())
}

fn outlines_traced_for_equivalence() -> Result<String, DrawError> {
    let mixed = UnionField::new(
        FieldMember::Rounded(rounded(0.0, 0.0, 30.0, 20.0, 8.0)?),
        vec![
            FieldMember::Contour(contour(&[[34.0, 2.0], [60.0, 10.0], [36.0, 24.0]])?),
            FieldMember::Hollow {
                outer: rounded(10.0, 22.0, 40.0, 30.0, 6.0)?,
                hole: rounded(20.0, 30.0, 16.0, 12.0, 4.0)?,
            },
        ],
        NonNegativeScalar::new(6.0)?,
        PixelRect::from_origin_size(0.0, 0.0, 60.0, 52.0)?,
    );
    let bar = union_of(rounded(0.0, 0.0, 96.0, 32.0, 16.0)?, &[], 0.0)?;
    let mut canonical = String::new();
    for (union, pixel) in [(&mixed, 1.0), (&mixed, 2.5), (&bar, 1.0)] {
        for points in outline_points(&traced(union, pixel)?) {
            let line: Vec<String> = (points.iter())
                .map(|[x, y]| format!("{:016x}{:016x}", x.to_bits(), y.to_bits()))
                .collect();
            canonical.push_str(&line.join("\t"));
            canonical.push('\n');
        }
        canonical.push('\n');
    }
    Ok(canonical)
}

#[test]
fn traced_outlines_keep_the_points_traced_by_sampling_every_corner() -> Result<(), DrawError> {
    assert_eq!(
        outlines_traced_for_equivalence()?,
        include_str!("tests/outlines_traced_at_every_corner.tsv")
    );
    Ok(())
}
