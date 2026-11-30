// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::prelude::Dp;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(Dp::new(x), Dp::new(y), Dp::new(width), Dp::new(height))
}

fn part(source: [f64; 4], destination: [f64; 4]) -> Result<Option<VisiblePart>, DrawError> {
    let [x, y, width, height] = source;
    let [to_x, to_y, to_width, to_height] = destination;
    Ok(Some(VisiblePart {
        source: PixelRect::from_origin_size(x, y, width, height)?,
        destination: PixelRect::from_origin_size(to_x, to_y, to_width, to_height)?,
    }))
}

#[test]
fn a_frame_on_the_box_uses_the_whole_image() -> Result<(), DrawError> {
    let wide = rect(0.0, 0.0, 100.0, 50.0);
    assert_eq!(
        visible_part(wide, wide, (400, 200))?,
        part([0.0, 0.0, 400.0, 200.0], [0.0, 0.0, 100.0, 50.0])?
    );
    Ok(())
}

#[test]
fn a_frame_larger_than_the_box_crops_the_image_by_the_image_pixels_in_one_dp()
-> Result<(), DrawError> {
    let zoomed = rect(-50.0, -25.0, 200.0, 100.0);
    assert_eq!(
        visible_part(rect(10.0, 20.0, 100.0, 50.0), zoomed, (400, 200))?,
        part([100.0, 50.0, 200.0, 100.0], [10.0, 20.0, 100.0, 50.0])?
    );
    Ok(())
}

#[test]
fn a_frame_smaller_than_the_box_draws_the_whole_image_inside_the_frame() -> Result<(), DrawError> {
    let small = rect(25.0, 25.0, 50.0, 50.0);
    assert_eq!(
        visible_part(rect(10.0, 10.0, 100.0, 100.0), small, (100, 100))?,
        part([0.0, 0.0, 100.0, 100.0], [35.0, 35.0, 50.0, 50.0])?
    );
    Ok(())
}

#[test]
fn a_frame_with_a_zero_or_infinite_size_has_no_visible_part() -> Result<(), DrawError> {
    let destination = rect(0.0, 0.0, 100.0, 100.0);
    let flat = rect(0.0, 0.0, 0.0, 100.0);
    assert_eq!(visible_part(destination, flat, (100, 100))?, None);
    let endless = rect(0.0, 0.0, 100.0, f64::INFINITY);
    assert_eq!(visible_part(destination, endless, (100, 100))?, None);
    Ok(())
}
