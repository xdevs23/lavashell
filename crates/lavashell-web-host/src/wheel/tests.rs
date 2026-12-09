// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::units::{Dp, NumberError};

fn wheel(delta_x: f64, delta_y: f64, delta_mode: DeltaMode) -> WheelInput {
    WheelInput {
        x: 10.0,
        y: 20.0,
        delta_x,
        delta_y,
        delta_mode,
        control: false,
    }
}

fn units() -> Result<WheelUnits, NumberError> {
    Ok(WheelUnits {
        line: PositiveDp::try_new(Dp::new(18.0))?,
        page: Size::new(Dp::new(400.0), Dp::new(300.0)),
    })
}

fn point(x: f64, y: f64) -> Point {
    Point::new(Dp::new(x), Dp::new(y))
}

#[test]
fn the_delta_mode_reads_the_dom_unit_numbers() {
    assert_eq!(DeltaMode::try_from(0), Ok(DeltaMode::Pixel));
    assert_eq!(DeltaMode::try_from(1), Ok(DeltaMode::Line));
    assert_eq!(DeltaMode::try_from(2), Ok(DeltaMode::Page));
    assert_eq!(DeltaMode::try_from(3), Err(UnknownDeltaMode(3)));
}

#[test]
fn a_pixel_delta_scrolls_by_as_many_dp_along_both_axes() -> Result<(), NumberError> {
    let delta = wheel(-4.0, 12.5, DeltaMode::Pixel).scroll_delta(units()?);
    assert_eq!(delta, Some(point(-4.0, 12.5)));
    Ok(())
}

#[test]
fn a_line_delta_scrolls_by_the_line_height() -> Result<(), NumberError> {
    let delta = wheel(1.0, 3.0, DeltaMode::Line).scroll_delta(units()?);
    assert_eq!(delta, Some(point(18.0, 54.0)));
    Ok(())
}

#[test]
fn a_page_delta_scrolls_by_the_canvas_size_along_each_axis() -> Result<(), NumberError> {
    let delta = wheel(0.5, -1.0, DeltaMode::Page).scroll_delta(units()?);
    assert_eq!(delta, Some(point(200.0, -300.0)));
    Ok(())
}

#[test]
fn a_still_or_unbounded_delta_scrolls_nothing() -> Result<(), NumberError> {
    assert_eq!(
        wheel(0.0, 0.0, DeltaMode::Pixel).scroll_delta(units()?),
        None
    );
    assert_eq!(
        wheel(f64::NAN, 1.0, DeltaMode::Line).scroll_delta(units()?),
        None
    );
    assert_eq!(
        wheel(1.0, f64::INFINITY, DeltaMode::Page).scroll_delta(units()?),
        None
    );
    Ok(())
}

#[test]
fn the_wheel_position_is_a_css_point() {
    assert_eq!(
        wheel(0.0, 1.0, DeltaMode::Pixel).position(),
        Some(point(10.0, 20.0))
    );
}
