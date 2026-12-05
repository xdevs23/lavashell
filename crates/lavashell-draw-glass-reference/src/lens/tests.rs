// SPDX-License-Identifier: GPL-3.0-only
use super::LensField;
use lavashell_draw::{
    ContourField, CornerRadii, DrawError, PixelRect, RoundedBox, RoundedRect, VectorPoint,
};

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

#[test]
fn two_boxes_closer_than_their_lens_melt_across_the_gap() -> Result<(), DrawError> {
    let left = rounded(0.0, 0.0, 20.0, 20.0, 4.0)?;
    let right = rounded(22.0, 0.0, 20.0, 20.0, 4.0)?;
    let extent = rounded(0.0, 0.0, 42.0, 20.0, 0.0)?;
    let gap = [21.0, 10.0];
    assert!(LensField::of_box(left, gap).field.distance > 0.0);
    assert!(LensField::of_box(right, gap).field.distance > 0.0);
    let melted = LensField::of_union(
        LensField::of_box(left, gap),
        [LensField::of_box(right, gap)],
        0.0,
        LensField::of_box(extent, gap),
    );
    assert!(melted.field.distance < 0.0);
    Ok(())
}

const STEEPEST_TURN_PER_LENS_LENGTH: f64 = 3.0;

fn ring_around(center: [f64; 2], corners: u32, radius_at: impl Fn(u32) -> f64) -> Vec<[f64; 2]> {
    (0..corners)
        .map(|corner| {
            let angle = std::f64::consts::TAU * f64::from(corner) / f64::from(corners);
            let radius = radius_at(corner);
            [
                center[0] + radius * libm::cos(angle),
                center[1] + radius * libm::sin(angle),
            ]
        })
        .collect()
}

fn star() -> Vec<[f64; 2]> {
    ring_around(
        [60.0, 60.0],
        24,
        |corner| {
            if corner % 2 == 0 { 50.0 } else { 26.0 }
        },
    )
}

fn circle() -> Vec<[f64; 2]> {
    ring_around([60.0, 60.0], 16, |_| 45.0)
}

fn lens_radius(ring: &[[f64; 2]]) -> f64 {
    let span = |axis: usize| {
        let values = ring.iter().map(|point| point[axis]);
        values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
    };
    span(0).min(span(1)) / 2.0
}

fn grid_points() -> impl Iterator<Item = [f64; 2]> {
    (0..120).flat_map(|y| (0..120).map(move |x| [f64::from(x) + 0.5, f64::from(y) + 0.5]))
}

#[test]
fn contour_lens_distances_are_negative_half_a_lens_length_inside() -> Result<(), DrawError> {
    for ring in [star(), circle()] {
        let field = contour(&ring)?;
        let radius = lens_radius(&ring);
        for point in grid_points() {
            let lens = LensField::of_contour(&field, point, radius);
            assert!(
                field.exact(point).distance > -lens.length / 2.0 || lens.field.distance < 0.0,
                "at {point:?}: lens distance {}",
                lens.field.distance
            );
        }
    }
    Ok(())
}

#[test]
fn contour_lens_normals_turn_no_faster_than_their_lens_length() -> Result<(), DrawError> {
    for ring in [star(), circle()] {
        let field = contour(&ring)?;
        let radius = lens_radius(&ring);
        let inside = |point: [f64; 2]| field.exact(point).distance < 0.0;
        for point in grid_points().filter(|&point| inside(point)) {
            for next in [[point[0] + 1.0, point[1]], [point[0], point[1] + 1.0]] {
                if inside(next) {
                    let (here, there) = (
                        LensField::of_contour(&field, point, radius),
                        LensField::of_contour(&field, next, radius),
                    );
                    let turn = libm::hypot(
                        here.field.gradient[0] - there.field.gradient[0],
                        here.field.gradient[1] - there.field.gradient[1],
                    ) * here.length.max(there.length);
                    assert!(
                        turn <= STEEPEST_TURN_PER_LENS_LENGTH,
                        "at {point:?}: {turn}"
                    );
                }
            }
        }
    }
    Ok(())
}
