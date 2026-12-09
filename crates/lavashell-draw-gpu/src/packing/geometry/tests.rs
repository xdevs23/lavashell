// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{CornerRadii, CornerRadius, DrawError, RoundedRect};

const CORNER_QUADRANTS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

fn shape(
    edges: [f64; 4],
    radii: CornerRadii,
    transform: AffineTransform,
) -> Result<RoundedRectShape, DrawError> {
    let [min_x, min_y, max_x, max_y] = edges;
    RoundedRectShape::new(
        RoundedRect::new(PixelRect::from_edges(min_x, min_y, max_x, max_y)?, radii),
        transform,
    )
}

fn lies_inside(shape: &RoundedRectShape, (x, y): (f64, f64)) -> bool {
    let [m0, _zero_shear_y, _zero_shear_x, m3, m4, m5] = shape.transform().matrix();
    let (x, y) = ((x - m4) / m0, (y - m5) / m3);
    let rect = shape.rect();
    let center = (
        f64::midpoint(rect.min_x(), rect.max_x()),
        f64::midpoint(rect.min_y(), rect.max_y()),
    );
    let corners = shape.radii().clockwise_from_top_left();
    let inside_rect =
        (rect.min_x()..=rect.max_x()).contains(&x) && (rect.min_y()..=rect.max_y()).contains(&y);
    inside_rect
        && (corners.into_iter().zip(CORNER_QUADRANTS)).all(|(radii, (toward_x, toward_y))| {
            let corner_x = center.0 + toward_x * (rect.width() / 2.0 - radii.x());
            let corner_y = center.1 + toward_y * (rect.height() / 2.0 - radii.y());
            let in_corner_square =
                (x - corner_x) * toward_x > 0.0 && (y - corner_y) * toward_y > 0.0;
            !in_corner_square
                || ((x - corner_x) / radii.x()).powi(2) + ((y - corner_y) / radii.y()).powi(2)
                    <= 1.0
        })
}

#[test]
fn every_corner_of_the_hole_left_out_of_a_band_lies_inside_its_inner_shape()
-> Result<(), GpuDrawError> {
    let mixed = CornerRadii::new(
        CornerRadius::elliptical(12.0, 30.0)?,
        CornerRadius::elliptical(40.0, 8.0)?,
        CornerRadius::elliptical(0.0, 0.0)?,
        CornerRadius::elliptical(25.0, 25.0)?,
    );
    let mirrored = AffineTransform::new([-2.5, 0.0, 0.0, 3.25, 400.0, 7.0])?;
    let shapes = [
        (
            [468.75, 948.75, 971.25, 1451.25],
            CornerRadii::uniform(251.25)?,
            AffineTransform::IDENTITY,
        ),
        (
            [127.0, 2867.0, 1313.0, 3053.0],
            CornerRadii::uniform(93.0)?,
            AffineTransform::IDENTITY,
        ),
        (
            [10.5, 20.25, 300.0, 140.0],
            mixed,
            AffineTransform::IDENTITY,
        ),
        (
            [10.0, 10.0, 90.0, 50.0],
            CornerRadii::uniform(18.0)?,
            mirrored,
        ),
        (
            [4.0, 4.0, 60.0, 60.0],
            CornerRadii::uniform(0.001)?,
            AffineTransform::IDENTITY,
        ),
    ];
    for (edges, radii, transform) in shapes {
        let inner = shape(edges, radii, transform)?;
        let hole = covered_hole(&inner);
        assert!(
            hole.is_some_and(|hole| hole.corners().into_iter().all(|at| lies_inside(&inner, at))),
            "{hole:?} reaches outside {inner:?}"
        );
    }
    Ok(())
}

#[test]
fn the_hole_left_out_of_a_ring_spans_the_square_inscribed_in_its_inner_circle_less_a_pixel_on_each_side()
-> Result<(), GpuDrawError> {
    let radius = 251.25;
    let inner = shape(
        [
            720.0 - radius,
            1200.0 - radius,
            720.0 + radius,
            1200.0 + radius,
        ],
        CornerRadii::uniform(radius)?,
        AffineTransform::IDENTITY,
    )?;
    let inscribed_side = radius * std::f64::consts::SQRT_2;
    let hole = covered_hole(&inner);
    assert!(
        hole.is_some_and(|hole| hole.width().min(hole.height()) >= inscribed_side - 2.0),
        "{hole:?} leaves out less than the square of side {inscribed_side} inscribed in the ring"
    );
    Ok(())
}
