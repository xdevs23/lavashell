// SPDX-License-Identifier: GPL-3.0-only
use super::{MOUSE, OUTPUT, at, enter, leave, motion, shown, surface};
use crate::input::{MotionEvent, MotionTranslator, MouseAction, MousePosition, ShownSurface};
use crate::scroll_factors::ScrollFactors;
use crate::tests::TestError;
use crate::tests::motion::{holding, hovering, mouse};
use lavashell_core::geometry::{PixelScale, PixelSize, ScaledViewport, Size, Viewport};
use lavashell_core::units::{Density, DpExt, Finite, NumberError, Positive};
use lavashell_platform::{DeviceEvent, InputSerial};

const HORIZONTAL_PIXELS: f64 = 48.0;
const VERTICAL_PIXELS: f64 = 64.0;

fn factors() -> Result<ScrollFactors, NumberError> {
    Ok(ScrollFactors {
        horizontal_pixels: Positive::try_new(HORIZONTAL_PIXELS)?,
        vertical_pixels: Positive::try_new(VERTICAL_PIXELS)?,
    })
}

fn scroll(position: MousePosition, right: f64, up: f64) -> Result<MotionEvent, NumberError> {
    Ok(mouse(MouseAction::Scroll {
        position,
        right: Finite::try_new(right)?,
        up: Finite::try_new(up)?,
    }))
}

fn scrolled(
    recorded: Vec<MotionEvent>,
    shown: ShownSurface,
    scroll_factors: Option<ScrollFactors>,
) -> Vec<DeviceEvent> {
    let mut translator = MotionTranslator::new(OUTPUT);
    (recorded.into_iter().zip(1..))
        .flat_map(|(event, serial)| {
            translator.translate(event, InputSerial(serial), Some(shown), scroll_factors)
        })
        .collect()
}

fn scrolled_at_density(
    recorded: Vec<MotionEvent>,
    density: Density,
) -> Result<Vec<DeviceEvent>, TestError> {
    Ok(scrolled(recorded, shown(density)?, Some(factors()?)))
}

fn axis(x: f64, y: f64, right: f64, down: f64) -> DeviceEvent {
    DeviceEvent::Axis {
        pointer: MOUSE,
        at: at(x, y),
        delta: at(right, down),
    }
}

#[test]
fn a_wheel_rolled_toward_the_user_scrolls_down_with_a_positive_delta_as_on_wayland()
-> Result<(), TestError> {
    let rolled = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        scroll(hovering(10.0, 10.0), 0.0, -1.0)?,
    ];
    let expected = [enter(10.0, 10.0)?, axis(10.0, 10.0, 0.0, VERTICAL_PIXELS)];
    assert_eq!(scrolled_at_density(rolled, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_wheel_rolled_away_from_the_user_scrolls_up_with_a_negative_delta_as_on_wayland()
-> Result<(), TestError> {
    let rolled = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        scroll(hovering(10.0, 10.0), 0.0, 0.5)?,
    ];
    let expected = [enter(10.0, 10.0)?, axis(10.0, 10.0, 0.0, -32.0)];
    assert_eq!(scrolled_at_density(rolled, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_wheel_tilted_right_scrolls_right_and_tilted_left_scrolls_left_as_on_wayland()
-> Result<(), TestError> {
    let tilted = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        scroll(hovering(10.0, 10.0), 1.0, 0.0)?,
        scroll(hovering(10.0, 10.0), -0.5, 0.0)?,
    ];
    let expected = [
        enter(10.0, 10.0)?,
        axis(10.0, 10.0, HORIZONTAL_PIXELS, 0.0),
        axis(10.0, 10.0, -24.0, 0.0),
    ];
    assert_eq!(scrolled_at_density(tilted, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_scroll_on_both_axes_moves_by_the_factor_of_each_axis() -> Result<(), TestError> {
    let rolled = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        scroll(hovering(10.0, 10.0), 2.0, 1.0)?,
    ];
    let expected = [
        enter(10.0, 10.0)?,
        axis(10.0, 10.0, 2.0 * HORIZONTAL_PIXELS, -VERTICAL_PIXELS),
    ];
    assert_eq!(scrolled_at_density(rolled, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn the_scrolled_pixels_turn_into_dp_at_the_display_density() -> Result<(), TestError> {
    let rolled = vec![
        mouse(MouseAction::Move(hovering(20.0, 40.0))),
        scroll(hovering(20.0, 40.0), 1.0, -1.0)?,
    ];
    let expected = [
        enter(10.0, 20.0)?,
        axis(10.0, 20.0, HORIZONTAL_PIXELS / 2.0, VERTICAL_PIXELS / 2.0),
    ];
    let density = Density::from_ratio(2.0, 1.0)?;
    assert_eq!(scrolled_at_density(rolled, density)?, expected);
    Ok(())
}

#[test]
fn the_scrolled_pixels_follow_the_scale_of_a_surface_stretched_over_the_window()
-> Result<(), TestError> {
    let viewport = Viewport::new(Size::new(100.dp(), 100.dp()), Density::ONE);
    let stretched = ShownSurface {
        id: surface()?,
        scaled_viewport: ScaledViewport {
            viewport,
            scale: PixelScale::filling(viewport, PixelSize::new(200, 400))?,
        },
    };
    let rolled = vec![
        mouse(MouseAction::Move(hovering(20.0, 40.0))),
        scroll(hovering(20.0, 40.0), 1.0, -1.0)?,
    ];
    let expected = [
        enter(10.0, 10.0)?,
        axis(10.0, 10.0, HORIZONTAL_PIXELS / 2.0, VERTICAL_PIXELS / 4.0),
    ];
    assert_eq!(scrolled(rolled, stretched, Some(factors()?)), expected);
    Ok(())
}

#[test]
fn a_scroll_over_the_surface_enters_it_once_before_the_first_scroll() -> Result<(), TestError> {
    let rolled = vec![
        scroll(hovering(10.0, 10.0), 0.0, -1.0)?,
        scroll(hovering(12.0, 10.0), 0.0, -1.0)?,
        mouse(MouseAction::Move(hovering(14.0, 10.0))),
    ];
    let expected = [
        enter(10.0, 10.0)?,
        axis(10.0, 10.0, 0.0, VERTICAL_PIXELS),
        axis(12.0, 10.0, 0.0, VERTICAL_PIXELS),
        motion(14.0, 10.0),
    ];
    assert_eq!(scrolled_at_density(rolled, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_scroll_outside_the_surface_leaves_it_unless_a_button_is_held() -> Result<(), TestError> {
    let rolled = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        scroll(holding(150.0, 10.0), 0.0, -1.0)?,
        scroll(hovering(150.0, 10.0), 0.0, -1.0)?,
        scroll(hovering(160.0, 10.0), 0.0, -1.0)?,
    ];
    let expected = [
        enter(10.0, 10.0)?,
        axis(150.0, 10.0, 0.0, VERTICAL_PIXELS),
        leave(),
    ];
    assert_eq!(scrolled_at_density(rolled, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_scroll_without_wheel_steps_reports_nothing_and_does_not_enter() -> Result<(), TestError> {
    let unmoved = vec![
        scroll(hovering(10.0, 10.0), 0.0, 0.0)?,
        scroll(hovering(10.0, 10.0), -0.0, -0.0)?,
    ];
    assert_eq!(scrolled_at_density(unmoved, Density::ONE)?, []);
    Ok(())
}

#[test]
fn a_scroll_before_any_usable_scroll_factors_reports_nothing() -> Result<(), TestError> {
    let rolled = vec![scroll(hovering(10.0, 10.0), 1.0, 1.0)?];
    assert_eq!(scrolled(rolled, shown(Density::ONE)?, None), []);
    Ok(())
}

#[test]
fn a_scroll_whose_distance_overflows_to_an_infinite_dp_delta_reports_nothing()
-> Result<(), TestError> {
    let rolled = vec![scroll(hovering(10.0, 10.0), f64::MAX, 0.0)?];
    let half_a_pixel_per_dp = Density::from_ratio(1.0, 2.0)?;
    assert_eq!(scrolled_at_density(rolled, half_a_pixel_per_dp)?, []);
    Ok(())
}
