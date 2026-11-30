// SPDX-License-Identifier: GPL-3.0-only
use super::{FillRule, PathCommand, PathContour, PathData};
use crate::DrawError;
use crate::geometry::{PixelExtent, PixelRect, VectorPoint};

fn rectangle(min: (f64, f64), max: (f64, f64)) -> Result<PathContour, DrawError> {
    let corner = |x: f64, y: f64| VectorPoint::new(x, y);
    Ok(PathContour::new(vec![
        PathCommand::MoveTo(corner(min.0, min.1)?),
        PathCommand::LineTo(corner(max.0, min.1)?),
        PathCommand::LineTo(corner(max.0, max.1)?),
        PathCommand::LineTo(corner(min.0, max.1)?),
        PathCommand::Close,
    ]))
}

fn centre_lies_within(min: (f64, f64), max: (f64, f64), (x, y): (u32, u32)) -> bool {
    let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    min.0 < x && x < max.0 && min.1 < y && y < max.1
}

fn is_covered(rects: &[PixelRect], (x, y): (u32, u32)) -> bool {
    let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    (rects.iter())
        .any(|rect| rect.min_x() < x && x < rect.max_x() && rect.min_y() < y && y < rect.max_y())
}

#[test]
fn a_cell_is_inside_when_its_centre_lies_inside_the_path_under_its_fill_rule()
-> Result<(), DrawError> {
    let (outer_min, outer_max) = ((1.4, 1.6), (8.6, 7.4));
    let (hole_min, hole_max) = ((3.6, 3.4), (5.4, 5.6));
    let path = PathData::from_contours(vec![
        rectangle(outer_min, outer_max)?,
        rectangle(hole_min, hole_max)?,
    ]);
    let extent = PixelExtent::new(10, 9)?;
    for rule in FillRule::ALL {
        let inside = path.cells_inside(extent, rule)?;
        for cell in (0..9).flat_map(|y| (0..10).map(move |x| (x, y))) {
            let in_hole = centre_lies_within(hole_min, hole_max, cell);
            let expected = centre_lies_within(outer_min, outer_max, cell)
                && (rule == FillRule::NonZero || !in_hole);
            assert_eq!(
                is_covered(&inside, cell),
                expected,
                "{rule:?}, cell {cell:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn rows_with_the_same_cells_inside_join_into_one_rect() -> Result<(), DrawError> {
    let path = PathData::from_contours(vec![rectangle((2.2, 3.0), (7.7, 6.1))?]);
    let inside = path.cells_inside(PixelExtent::new(10, 9)?, FillRule::EvenOdd)?;
    assert_eq!(inside, [PixelRect::from_edges(2.0, 3.0, 8.0, 6.0)?]);
    Ok(())
}

#[test]
fn cells_inside_end_at_the_edge_of_the_extent() -> Result<(), DrawError> {
    let path = PathData::from_contours(vec![rectangle((-5.0, -5.0), (20.0, 20.0))?]);
    let inside = path.cells_inside(PixelExtent::new(4, 3)?, FillRule::NonZero)?;
    assert_eq!(inside, [PixelRect::from_edges(0.0, 0.0, 4.0, 3.0)?]);
    Ok(())
}

#[test]
fn an_empty_path_has_no_cells_inside() -> Result<(), DrawError> {
    let inside = PathData::default().cells_inside(PixelExtent::new(4, 3)?, FillRule::NonZero)?;
    assert_eq!(inside, []);
    Ok(())
}
