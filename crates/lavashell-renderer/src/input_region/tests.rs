// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_core::geometry::Point;
use lavashell_core::shape::{Corners, Polygon, RoundedRect};
use lavashell_core::units::Dp;

fn cells_of(outline: &SurfaceOutline, size: Size) -> Result<Vec<Rect>, TestError> {
    Ok(input_cells(&outline_path(outline)?, size)?)
}

fn centre(cell: u32) -> f64 {
    f64::from(cell) + 0.5
}

fn takes_input(cells: &[Rect], x: u32, y: u32) -> bool {
    let (x, y) = (centre(x), centre(y));
    (cells.iter()).any(|cells| {
        let (left, top) = (cells.x.get(), cells.y.get());
        let (right, bottom) = (
            (cells.x + cells.width).get(),
            (cells.y + cells.height).get(),
        );
        left < x && x < right && top < y && y < bottom
    })
}

fn within(min: (f64, f64), max: (f64, f64), x: u32, y: u32) -> bool {
    let (x, y) = (centre(x), centre(y));
    min.0 < x && x < max.0 && min.1 < y && y < max.1
}

fn point(x: f64, y: f64) -> Point {
    Point::new(Dp::new(x), Dp::new(y))
}

#[test]
fn input_cells_are_the_cells_whose_centre_lies_inside_the_even_odd_outline() -> Result<(), TestError>
{
    for (width, height) in [(96_u32, 64_u32), (120, 90)] {
        let (w, h) = (f64::from(width), f64::from(height));
        let outline = SurfaceOutline::Contours(vec![
            Polygon::new([
                point(3.2, 3.3),
                point(w - 4.3, 3.3),
                point(w - 4.3, h - 4.2),
                point(w * 0.55, h - 4.2),
                point(w * 0.55, h * 0.6),
                point(3.2, h * 0.6),
            ])?,
            Polygon::new([
                point(12.1, 12.2),
                point(30.1, 12.2),
                point(30.1, 28.2),
                point(12.1, 28.2),
            ])?,
        ]);
        let cells = cells_of(&outline, Size::new(Dp::new(w), Dp::new(h)))?;
        for y in 0..height {
            for x in 0..width {
                let top = within((3.2, 3.3), (w - 4.3, h * 0.6), x, y);
                let foot = within((w * 0.55, h * 0.6), (w - 4.3, h - 4.2), x, y);
                let hole = within((12.1, 12.2), (30.1, 28.2), x, y);
                let expected = (top || foot) && !hole;
                assert_eq!(
                    takes_input(&cells, x, y),
                    expected,
                    "{width}x{height}, cell {x},{y}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn an_empty_outline_takes_no_input() -> Result<(), TestError> {
    let size = Size::new(Dp::new(96.0), Dp::new(64.0));
    assert_eq!(cells_of(&SurfaceOutline::Empty, size)?, []);
    Ok(())
}

fn rounded_outline(rect: Rect, radius: Dp) -> SurfaceOutline {
    SurfaceOutline::Rounded(RoundedRect::new(rect, Corners::all(radius)))
}

#[test]
fn rounded_outlines_at_fractional_offsets_leave_their_corners_out_of_the_input()
-> Result<(), TestError> {
    for phase in [0.0, 0.25, 0.75] {
        let rect = Rect::new(
            Dp::new(phase),
            Dp::new(phase),
            Dp::new(320.0),
            Dp::new(124.0),
        );
        let size = Size::new(Dp::new(321.0), Dp::new(125.0));
        let cells = cells_of(&rounded_outline(rect, Dp::new(14.0)), size)?;
        for (x, y, expected) in [
            (1, 1, false),
            (160, 62, true),
            (318, 1, false),
            (318, 122, false),
        ] {
            assert_eq!(
                takes_input(&cells, x, y),
                expected,
                "phase {phase} cell {x},{y}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_degenerate_rounded_outline_takes_no_input_and_a_non_finite_one_fails() -> Result<(), TestError>
{
    let size = Size::new(Dp::new(10.0), Dp::new(10.0));
    let degenerate = rounded_outline(Rect::default(), Dp::new(14.0));
    assert_eq!(cells_of(&degenerate, size)?, []);
    let rect = Rect::new(Dp::ZERO, Dp::ZERO, Dp::new(10.0), Dp::new(10.0));
    let non_finite = rounded_outline(rect, Dp::new(f64::NAN));
    assert!(matches!(
        outline_path(&non_finite),
        Err(OutlineError::CornerRadii(NumberError::NotFinite))
    ));
    Ok(())
}

#[test]
fn a_surface_without_whole_cells_has_no_input_region() -> Result<(), TestError> {
    let size = Size::new(Dp::ZERO, Dp::new(10.0));
    let outline = outline_path(&SurfaceOutline::Empty)?;
    assert!(matches!(
        input_cells(&outline, size),
        Err(InputCellsError::Extent(CellExtentError::Extent { size: refused, .. })) if refused == size
    ));
    Ok(())
}
