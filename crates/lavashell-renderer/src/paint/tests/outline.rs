// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, assert_near, fill, leaf, premultiplied, rect, tree};
use crate::outline_path;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::shape::Polygon;
use lavashell_core::surface::SurfaceOutline;
use lavashell_draw::{PathData, WorkingPixel};
use num_traits::ToPrimitive;
use std::sync::Arc;

fn square(min: (f64, f64), max: (f64, f64)) -> Result<Polygon, TestError> {
    let corner = |x: f64, y: f64| Point::new(Dp::new(x), Dp::new(y));
    Ok(Polygon::new([
        corner(min.0, min.1),
        corner(max.0, min.1),
        corner(max.0, max.1),
        corner(min.0, max.1),
    ])?)
}

fn pixel_at(screen: &Screen, scale: f64, x: f64, y: f64) -> Result<WorkingPixel, TestError> {
    let pixel = |dp: f64| {
        (dp * scale)
            .floor()
            .to_u32()
            .ok_or(TestError::Missing("a pixel"))
    };
    Ok(screen.pixel(pixel(x)?, pixel(y)?))
}

#[test]
fn a_surface_outline_clears_its_holes_and_repaints_its_edges_without_accumulating()
-> Result<(), TestError> {
    let outline = SurfaceOutline::Contours(vec![
        square((3.2, 3.3), (91.7, 59.8))?,
        square((12.1, 12.2), (30.1, 28.2))?,
    ]);
    let card = tree([leaf(
        1,
        None,
        vec![fill(rect(0.0, 0.0, 96.0, 64.0), Color::WHITE)],
    )?])?;
    for (scale, width, height) in [(1.0, 96, 64), (1.5, 144, 96), (2.0, 192, 128)] {
        let mut screen = Screen::new(width, height, Affine::scale(scale, scale))?;
        screen.outline = Some(Arc::new(outline_path(&outline)?));
        screen.paint_all(&card)?;
        let unpainted = premultiplied(Color::WHITE, 0.0)?;
        assert_eq!(pixel_at(&screen, scale, 0.0, 0.0)?, unpainted);
        assert_eq!(pixel_at(&screen, scale, 20.0, 20.0)?, unpainted);
        assert_near(
            pixel_at(&screen, scale, 45.0, 10.0)?,
            premultiplied(Color::WHITE, 1.0)?,
        );
        let edge = pixel_at(&screen, scale, 3.2, 10.0)?;
        let [.., alpha] = edge.channels();
        assert!(alpha > 0.0 && alpha < 1.0, "{edge:?} at scale {scale}");
        for _ in 0..2 {
            screen.paint(&card, Some(rect(0.0, 0.0, 48.0, 64.0)))?;
            assert_eq!(pixel_at(&screen, scale, 3.2, 10.0)?, edge);
        }
    }
    Ok(())
}

#[test]
fn an_empty_outline_paints_nothing() -> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    screen.outline = Some(Arc::new(PathData::default()));
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![fill(rect(0.0, 0.0, 40.0, 30.0), Color::WHITE)],
    )?])?)?;
    let unpainted = premultiplied(Color::WHITE, 0.0)?;
    assert!(screen.pixels().iter().all(|pixel| *pixel == unpainted));
    Ok(())
}

#[test]
fn an_outline_in_dp_clips_the_scaled_pixels() -> Result<(), TestError> {
    let outline = SurfaceOutline::Contours(vec![square((2.0, 2.0), (10.0, 10.0))?]);
    let mut screen = Screen::new(40, 30, Affine::scale(2.0, 2.0))?;
    screen.outline = Some(Arc::new(outline_path(&outline)?));
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![fill(rect(0.0, 0.0, 20.0, 15.0), Color::WHITE)],
    )?])?)?;
    assert_near(screen.pixel(5, 5), premultiplied(Color::WHITE, 1.0)?);
    assert_near(screen.pixel(19, 19), premultiplied(Color::WHITE, 1.0)?);
    assert_near(screen.pixel(20, 5), premultiplied(Color::WHITE, 0.0)?);
    assert_near(screen.pixel(3, 5), premultiplied(Color::WHITE, 0.0)?);
    Ok(())
}
