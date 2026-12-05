// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, premultiplied};
use crate::test_error::TestError;
use crate::test_pixels::assert_near;
use lavashell_core::prelude::*;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 48;
const RED: Color = Color::rgb(0x00ff_0000);
const BLUE: Color = Color::rgb(0x0000_00ff);
const BAND_ROW: u32 = 24;

fn red_to_blue_around(center: Point) -> Gradient {
    let kind = GradientKind::Radial {
        center,
        radius: 40.dp(),
    };
    Gradient::new(kind, [ColorStop::new(0.0, RED), ColorStop::new(1.0, BLUE)])
}

fn stroked(shape: impl Into<Shape>, stroke: Stroke) -> Result<Screen, TestError> {
    let shape = shape.into();
    Screen::new(WIDTH, HEIGHT, Affine::IDENTITY)?
        .drawn(move |drawing| drawing.stroke(shape.clone(), stroke.clone()))
}

fn card() -> RoundedRect {
    RoundedRect::new(
        Rect::new(4.dp(), 4.dp(), 88.dp(), 40.dp()),
        Corners::all(8.dp()),
    )
}

fn red_share(screen: &Screen, x: u32, y: u32) -> f64 {
    let [red, _green_tells_neither_end, blue] = screen.pixel(x, y).color_channels();
    red / (red + blue)
}

#[test]
fn a_radial_gradient_border_shades_the_band_from_its_center_and_leaves_the_inside_clear()
-> Result<(), TestError> {
    let stroke = Stroke::new(red_to_blue_around(Point::new(5.5.dp(), 24.5.dp())), 4.dp())?;
    let screen = stroked(card(), stroke)?;
    assert_near(screen.pixel(5, BAND_ROW), premultiplied(RED, 1.0)?);
    assert_near(screen.pixel(90, BAND_ROW), premultiplied(BLUE, 1.0)?);
    assert!(red_share(&screen, 20, 5) > red_share(&screen, 40, 5));
    assert!(red_share(&screen, 40, 5) > red_share(&screen, 60, 5));
    for (x, y) in [(10, BAND_ROW), (48, BAND_ROW), (85, BAND_ROW), (48, 10)] {
        assert_eq!(screen.pixel(x, y).alpha(), 0.0, "({x}, {y})");
    }
    assert_eq!(screen.pixel(1, BAND_ROW).alpha(), 0.0);
    Ok(())
}

#[test]
fn a_radial_gradient_stroke_follows_a_polygon_outline() -> Result<(), TestError> {
    let square = Polygon::new([
        Point::new(20.dp(), 8.dp()),
        Point::new(60.dp(), 8.dp()),
        Point::new(60.dp(), 40.dp()),
        Point::new(20.dp(), 40.dp()),
    ])?;
    let stroke = Stroke::new(red_to_blue_around(Point::new(21.dp(), 24.dp())), 2.dp())?
        .placement(BorderPlacement::Center);
    let screen = stroked(Shape::Contour(square), stroke)?;
    assert!(red_share(&screen, 20, BAND_ROW) > 0.9);
    assert!(red_share(&screen, 59, BAND_ROW) < red_share(&screen, 20, BAND_ROW));
    assert!(screen.pixel(59, BAND_ROW).alpha() > 0.4);
    assert_eq!(screen.pixel(40, BAND_ROW).alpha(), 0.0);
    Ok(())
}
