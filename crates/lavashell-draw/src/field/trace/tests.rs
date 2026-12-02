// SPDX-License-Identifier: GPL-3.0-only
use super::arc::{ArcBound, LevelPoint, arc_bound};
use super::cells::GridCell;
use super::simplification::simplified;
use super::{ZeroLevel, length_between, loops_through};
use crate::DrawError;
use crate::field::UnionField;
use crate::field::tests::{
    keys, largest_distance_along, mixed_union, outline_points, rounded, scattered_union,
    single_box, traced, union_of,
};
use crate::geometry::{PixelExtent, VectorPoint};
use crate::path::{FLATTENING_TOLERANCE_PX, FlatSegment};
use crate::scalar::PositiveScalar;
use std::collections::BTreeSet;

fn traced_fields() -> Result<Vec<(UnionField, f64)>, DrawError> {
    let mut fields = vec![
        (mixed_union()?, 1.0),
        (mixed_union()?, 2.5),
        (mixed_union()?, 0.3),
        (
            union_of(rounded(0.0, 0.0, 96.0, 32.0, 16.0)?, &[], 0.0)?,
            1.0,
        ),
        (keys(6, 3, 12.0)?, 1.0),
        (keys(6, 3, 0.0)?, 0.7),
        (single_box(8.0)?, 1.0),
        (single_box(0.0)?, 1.0),
        (single_box(3.0)?, 0.25),
        (single_box(12.0)?, 2.0),
    ];
    for (seed, pixel) in (1..=24).zip([1.0, 0.5, 1.7].into_iter().cycle()) {
        fields.push((scattered_union(seed)?, pixel));
    }
    Ok(fields)
}

fn level_of(union: &UnionField, pixel: f64) -> Result<(ZeroLevel<'_>, PixelExtent), DrawError> {
    ZeroLevel::covering(union, PositiveScalar::new(pixel)?)
}

#[test]
fn every_cell_crossed_by_the_zero_level_lies_among_the_cells_near_it() -> Result<(), DrawError> {
    for (union, pixel) in traced_fields()? {
        let (level, grid) = level_of(&union, pixel)?;
        let near: BTreeSet<GridCell> = (level.blocks_near_zero_level(grid).iter())
            .flat_map(|block| {
                let columns = block.columns.clone();
                (block.rows.clone()).flat_map(move |row| {
                    columns.clone().map(move |column| GridCell { row, column })
                })
            })
            .collect();
        let inside: Vec<Vec<bool>> = (0..=grid.height())
            .map(|row| {
                (0..=grid.width())
                    .map(|column| level.is_inside(level.grid_point(column, row)))
                    .collect()
            })
            .collect();
        let mut crossed = 0;
        for (row, rows) in (0..).zip(inside.windows(2)) {
            for (column, (top, bottom)) in (0..).zip(rows[0].windows(2).zip(rows[1].windows(2))) {
                let corners = [top[0], top[1], bottom[0], bottom[1]];
                if corners.iter().any(|&corner| corner != corners[0]) {
                    crossed += 1;
                    assert!(
                        near.contains(&GridCell { row, column }),
                        "pixel {pixel}: cell {row}, {column} crossed but culled"
                    );
                }
            }
        }
        assert!(
            crossed > 0 && near.len() < 4 * crossed,
            "pixel {pixel}: {} near cells for {crossed} crossed",
            near.len()
        );
    }
    Ok(())
}

#[test]
fn every_traced_outline_stays_within_the_flattening_tolerance_of_the_zero_level()
-> Result<(), DrawError> {
    for (union, pixel) in traced_fields()? {
        let largest = largest_distance_along(&union, &traced(&union, pixel)?);
        assert!(
            largest <= FLATTENING_TOLERANCE_PX * pixel,
            "pixel {pixel}: {largest}"
        );
    }
    Ok(())
}

fn distance_from_outline(point: VectorPoint, outline: &[VectorPoint]) -> f64 {
    let ends = outline.iter().skip(1).chain(outline.first());
    (outline.iter().zip(ends))
        .map(|(&start, &end)| {
            let coordinates = [point.x(), point.y()];
            length_between(
                coordinates,
                FlatSegment::between(start, end).nearest_to(coordinates),
            )
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_simplified_outline_keeps_every_traced_point_within_its_tolerance() -> Result<(), DrawError> {
    for (union, pixel) in traced_fields()? {
        let (level, grid) = level_of(&union, pixel)?;
        let (vertices, next) = level.crossings(grid);
        for vertices in loops_through(&vertices, &next) {
            let traced = level.refined_through(&vertices)?;
            let outline = simplified(&traced, level.simplification);
            assert!(outline.len() <= traced.len());
            assert!(outline.iter().all(|point| traced.contains(point)));
            for &point in &traced {
                let distance = distance_from_outline(point, &outline);
                assert!(
                    distance <= level.simplification,
                    "pixel {pixel}: {distance}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn points_along_a_straight_side_simplify_to_the_corners() -> Result<(), DrawError> {
    let jitter = 0.002;
    let square = (0..40)
        .map(|step| {
            [
                f64::from(step),
                if step % 2 == 0 { jitter } else { -jitter },
            ]
        })
        .chain((0..40).map(|step| [40.0, f64::from(step)]))
        .chain((0..40).map(|step| [40.0 - f64::from(step), 40.0]))
        .chain((0..40).map(|step| [0.0, 40.0 - f64::from(step)]))
        .map(|[x, y]| VectorPoint::new(x, y))
        .collect::<Result<Vec<_>, _>>()?;
    let corners: Vec<[f64; 2]> = (simplified(&square, 0.01).iter())
        .map(|point| [point.x(), point.y()])
        .collect();
    assert_eq!(
        corners,
        [[0.0, jitter], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]]
    );
    Ok(())
}

#[test]
fn a_sliver_thinner_than_the_tolerance_keeps_its_unsimplified_points() -> Result<(), DrawError> {
    let sliver = [[0.0, 0.0], [10.0, 0.001], [20.0, 0.0], [10.0, -0.001]]
        .into_iter()
        .map(|[x, y]| VectorPoint::new(x, y))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(simplified(&sliver, 0.01), sliver);
    Ok(())
}

#[test]
fn the_straight_sides_of_a_long_pill_trace_as_single_segments() -> Result<(), DrawError> {
    let pill = union_of(rounded(0.0, 0.0, 1240.0, 64.0, 32.0)?, &[], 0.0)?;
    let outline = outline_points(&traced(&pill, 1.0)?);
    assert_eq!(outline.len(), 1);
    let on_straight_sides = (outline[0].iter())
        .filter(|[x, _]| (40.0..1200.0).contains(x))
        .count();
    assert_eq!(on_straight_sides, 0);
    Ok(())
}

const ROUNDING: f64 = 1e-12;

fn level_point(point: [f64; 2], gradient: [f64; 2]) -> LevelPoint {
    LevelPoint { point, gradient }
}

#[test]
fn a_circular_arc_lies_within_the_triangle_of_its_end_tangents() {
    let (radius, half_angle) = (10.0, std::f64::consts::FRAC_PI_6);
    let (sine, cosine) = (libm::sin(half_angle), libm::cos(half_angle));
    let bound = arc_bound(
        level_point([radius * cosine, -radius * sine], [cosine, -sine]),
        level_point([radius * cosine, radius * sine], [cosine, sine]),
    );
    let half_chord = radius * sine;
    assert!((bound.farthest - half_chord * libm::tan(half_angle)).abs() < ROUNDING);
    assert!(radius * (1.0 - cosine) <= bound.farthest);
    assert_eq!(bound.bulging_toward, Some([1.0, 0.0]));
}

#[test]
fn an_arc_along_a_straight_side_stays_on_its_chord() {
    let bound = arc_bound(
        level_point([0.0, 0.0], [0.0, 1.0]),
        level_point([10.0, 0.0], [0.0, 1.0]),
    );
    assert_eq!(bound.farthest, 0.0);
}

#[test]
fn an_arc_leaving_and_arriving_along_parallel_tangents_bulges_to_no_one_side() {
    let tilt = 0.1_f64;
    let normal = [-libm::sin(tilt), libm::cos(tilt)];
    let bound = arc_bound(
        level_point([0.0, 0.0], normal),
        level_point([10.0, 0.0], normal),
    );
    assert!((bound.farthest - 5.0 * libm::tan(tilt)).abs() < ROUNDING);
    assert_eq!(bound.bulging_toward, None);
}

#[test]
fn an_arc_from_a_point_without_a_gradient_is_unbounded() {
    let bound = arc_bound(
        level_point([0.0, 0.0], [0.0, 0.0]),
        level_point([10.0, 0.0], [0.0, 1.0]),
    );
    assert_eq!(
        bound,
        ArcBound {
            farthest: f64::INFINITY,
            bulging_toward: None,
        }
    );
}
