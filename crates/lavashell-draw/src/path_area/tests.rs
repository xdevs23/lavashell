// SPDX-License-Identifier: GPL-3.0-only
use super::{FlattenedPath, PathArea, cells_inside_areas};
use crate::DrawError;
use crate::clip::ClipSide;
use crate::geometry::{AffineTransform, PixelExtent, PixelRect, VectorPoint};
use crate::path::{FillRule, PathCommand, PathContour, PathData};
use std::rc::Rc;

type Corners = ((f64, f64), (f64, f64));

fn rectangle(((min_x, min_y), (max_x, max_y)): Corners) -> Result<PathData, DrawError> {
    let corner = |x: f64, y: f64| VectorPoint::new(x, y);
    Ok(PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(corner(min_x, min_y)?),
        PathCommand::LineTo(corner(max_x, min_y)?),
        PathCommand::LineTo(corner(max_x, max_y)?),
        PathCommand::LineTo(corner(min_x, max_y)?),
        PathCommand::Close,
    ])]))
}

fn area(corners: Corners) -> Result<PathArea, DrawError> {
    PathArea::inside(
        &rectangle(corners)?,
        AffineTransform::IDENTITY,
        FillRule::EvenOdd,
    )
}

fn clipped(area: PathArea, corners: Corners, side: ClipSide) -> Result<PathArea, DrawError> {
    let clip = FlattenedPath::new(
        &rectangle(corners)?,
        AffineTransform::IDENTITY,
        FillRule::EvenOdd,
    )?;
    Ok(area.clipped(Rc::new(clip), side))
}

fn centre_lies_within(((min_x, min_y), (max_x, max_y)): Corners, (x, y): (u32, u32)) -> bool {
    let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    min_x < x && x < max_x && min_y < y && y < max_y
}

fn covers(rects: &[PixelRect], (x, y): (u32, u32)) -> usize {
    let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    (rects.iter())
        .filter(|rect| rect.min_x() < x && x < rect.max_x() && rect.min_y() < y && y < rect.max_y())
        .count()
}

fn assert_cells(rects: &[PixelRect], extent: PixelExtent, expected: impl Fn((u32, u32)) -> bool) {
    for cell in (0..extent.height()).flat_map(|y| (0..extent.width()).map(move |x| (x, y))) {
        assert_eq!(
            covers(rects, cell),
            usize::from(expected(cell)),
            "cell {cell:?}"
        );
    }
}

#[test]
fn an_area_clipped_inside_a_path_holds_the_cells_centred_inside_both() -> Result<(), DrawError> {
    let (filled, clip) = (((1.4, 1.6), (8.6, 7.4)), ((4.2, -3.0), (12.0, 5.3)));
    let extent = PixelExtent::new(10, 9)?;
    let rects = cells_inside_areas(&[clipped(area(filled)?, clip, ClipSide::Inside)?], extent)?;
    assert_cells(&rects, extent, |cell| {
        centre_lies_within(filled, cell) && centre_lies_within(clip, cell)
    });
    Ok(())
}

#[test]
fn an_area_clipped_outside_a_path_loses_its_cells_also_where_the_path_reaches_beyond_it()
-> Result<(), DrawError> {
    let (filled, hole) = (((1.4, 1.6), (8.6, 7.4)), ((5.2, 3.3), (11.0, 5.6)));
    let extent = PixelExtent::new(10, 9)?;
    let rects = cells_inside_areas(&[clipped(area(filled)?, hole, ClipSide::Outside)?], extent)?;
    assert_cells(&rects, extent, |cell| {
        centre_lies_within(filled, cell) && !centre_lies_within(hole, cell)
    });
    Ok(())
}

#[test]
fn overlapping_areas_cover_each_cell_once_and_touching_cells_join_into_one_rect()
-> Result<(), DrawError> {
    let (left, right, below) = (
        ((1.0, 1.0), (5.0, 4.0)),
        ((3.0, 1.0), (8.0, 4.0)),
        ((1.0, 6.0), (3.0, 8.0)),
    );
    let extent = PixelExtent::new(10, 9)?;
    let areas = [area(left)?, area(right)?, area(below)?];
    let rects = cells_inside_areas(&areas, extent)?;
    assert_eq!(
        rects,
        [
            PixelRect::from_edges(1.0, 1.0, 8.0, 4.0)?,
            PixelRect::from_edges(1.0, 6.0, 3.0, 8.0)?,
        ]
    );
    Ok(())
}

#[test]
fn an_area_under_a_transform_holds_the_cells_of_the_transformed_path() -> Result<(), DrawError> {
    let moved = PathArea::inside(
        &rectangle(((0.0, 0.0), (2.0, 3.0)))?,
        AffineTransform::new([2.0, 0.0, 0.0, 1.0, 3.0, 4.0])?,
        FillRule::NonZero,
    )?;
    let rects = cells_inside_areas(&[moved], PixelExtent::new(10, 9)?)?;
    assert_eq!(rects, [PixelRect::from_edges(3.0, 4.0, 7.0, 7.0)?]);
    Ok(())
}

#[test]
fn an_area_ends_at_the_edge_of_the_extent_and_an_empty_path_holds_no_cells() -> Result<(), DrawError>
{
    let extent = PixelExtent::new(4, 3)?;
    let beyond = cells_inside_areas(&[area(((-5.0, 1.0), (20.0, 20.0)))?], extent)?;
    assert_eq!(beyond, [PixelRect::from_edges(0.0, 1.0, 4.0, 3.0)?]);
    let empty = PathArea::inside(
        &PathData::default(),
        AffineTransform::IDENTITY,
        FillRule::NonZero,
    )?;
    assert_eq!(cells_inside_areas(&[empty], extent)?, []);
    Ok(())
}

#[test]
fn areas_wholly_above_or_below_the_extent_hold_no_cells_while_one_across_it_still_does()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(6, 5)?;
    let (above, below) = (((1.0, -9.0), (5.0, -2.0)), ((1.0, 5.5), (5.0, 12.0)));
    let outside = [area(above)?, area(below)?];
    assert_eq!(cells_inside_areas(&outside, extent)?, []);
    let across = ((2.0, 2.4), (4.0, 9.0));
    let reaching = [area(above)?, area(across)?, area(below)?];
    assert_eq!(
        cells_inside_areas(&reaching, extent)?,
        [PixelRect::from_edges(2.0, 2.0, 4.0, 5.0)?]
    );
    Ok(())
}
