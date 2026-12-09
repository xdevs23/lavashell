// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::units::Px;

fn layout(css_width: f64, css_height: f64, device_pixel_ratio: f64) -> CanvasLayout {
    CanvasLayout {
        css_width,
        css_height,
        device_pixel_ratio,
        device_pixels: None,
        css_line_height: 20.0,
    }
}

#[test]
fn css_pixels_are_dp_and_the_device_pixel_ratio_is_the_density() -> Result<(), UnusableLayout> {
    let geometry = CanvasGeometry::try_from(layout(400.0, 300.0, 2.0))?;
    let viewport = geometry.viewport();
    assert_eq!(viewport.size, Size::new(Dp::new(400.0), Dp::new(300.0)));
    assert_eq!(Density::from_scale(2.0), Some(viewport.density));
    assert_eq!(geometry.buffer, PixelSize::new(800, 600));
    assert_eq!(geometry.scaled_viewport.scale, PixelScale::SQUARE);
    assert_eq!(geometry.line_height.get(), Dp::new(20.0));
    Ok(())
}

#[test]
fn a_fractional_ratio_covers_the_canvas_with_whole_device_pixels() -> Result<(), UnusableLayout> {
    let geometry = CanvasGeometry::try_from(layout(101.0, 33.0, 1.25))?;
    assert_eq!(geometry.buffer, PixelSize::new(127, 42));
    let ScaledViewport { viewport, scale } = geometry.scaled_viewport;
    let corner = scale.point(viewport, Px::new(127.0), Px::new(42.0));
    let close = |length: Dp, expected: f64| (length.get() - expected).abs() < 1e-9;
    assert!(
        close(corner.x, 101.0) && close(corner.y, 33.0),
        "{corner:?}"
    );
    Ok(())
}

#[test]
fn reported_device_pixels_size_the_buffer() -> Result<(), UnusableLayout> {
    let mut reported = layout(100.0, 50.0, 1.5);
    reported.device_pixels = Some(PixelSize::new(151, 75));
    let geometry = CanvasGeometry::try_from(reported)?;
    assert_eq!(geometry.buffer, PixelSize::new(151, 75));
    let ScaledViewport { viewport, scale } = geometry.scaled_viewport;
    let (right, bottom) =
        scale.to_output_point(viewport, Point::new(Dp::new(100.0), Dp::new(50.0)));
    assert!((right.get() - 151.0).abs() < 1e-9 && (bottom.get() - 75.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn a_canvas_smaller_than_a_device_pixel_keeps_a_buffer_of_one_pixel() -> Result<(), UnusableLayout>
{
    let geometry = CanvasGeometry::try_from(layout(0.25, 0.5, 1.0))?;
    assert_eq!(geometry.buffer, PixelSize::new(1, 1));
    Ok(())
}

#[test]
fn a_canvas_that_rounds_to_no_device_pixels_gives_no_buffer() {
    let underflowing = layout(1e-300, 50.0, 1e-30);
    let refused = CanvasGeometry::try_from(underflowing);
    assert!(
        matches!(
            refused,
            Err(UnusableLayout::EmptyDevicePixels { pixels, .. }) if pixels.width == 0
        ),
        "{refused:?}"
    );
}

#[test]
fn a_ratio_that_is_not_a_positive_finite_number_gives_no_density() {
    for ratio in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let refused = CanvasGeometry::try_from(layout(100.0, 100.0, ratio));
        assert!(
            matches!(refused, Err(UnusableLayout::DevicePixelRatio(_))),
            "{ratio}: {refused:?}"
        );
    }
}

#[test]
fn an_empty_or_unbounded_canvas_shows_nothing() {
    for (width, height) in [
        (0.0, 10.0),
        (10.0, -1.0),
        (f64::NAN, 10.0),
        (10.0, f64::INFINITY),
    ] {
        let refused = CanvasGeometry::try_from(layout(width, height, 1.0));
        assert!(
            matches!(refused, Err(UnusableLayout::EmptyCanvas { .. })),
            "{width} by {height}: {refused:?}"
        );
    }
}

#[test]
fn reported_device_pixels_without_area_give_no_buffer() {
    let mut reported = layout(100.0, 50.0, 1.0);
    reported.device_pixels = Some(PixelSize::new(0, 50));
    let refused = CanvasGeometry::try_from(reported);
    assert!(
        matches!(refused, Err(UnusableLayout::EmptyDevicePixels { .. })),
        "{refused:?}"
    );
}

#[test]
fn a_line_height_that_is_not_positive_gives_no_wheel_line() {
    let mut flat = layout(100.0, 50.0, 1.0);
    flat.css_line_height = 0.0;
    let refused = CanvasGeometry::try_from(flat);
    assert!(
        matches!(refused, Err(UnusableLayout::LineHeight { .. })),
        "{refused:?}"
    );
}

#[test]
fn a_css_point_keeps_its_coordinates_as_dp_while_they_are_finite() {
    assert_eq!(
        css_point(12.5, -3.0),
        Some(Point::new(Dp::new(12.5), Dp::new(-3.0)))
    );
    assert_eq!(css_point(f64::NAN, 1.0), None);
    assert_eq!(css_point(1.0, f64::NEG_INFINITY), None);
}
