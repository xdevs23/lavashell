// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::Error;
use crate::test_error::TestError;
use lavashell_core::units::DpExt;
use lavashell_test_fixtures::issued_surface_id;
use sctk::seat::pointer::{AxisScroll, BTN_SIDE};
use std::time::Duration;

const MOUSE: PointerDevice = PointerDevice(1);

fn at() -> Point {
    Point::new(4.dp(), 2.dp())
}

const PRESSED_AT_MILLIS: u32 = 4_000_000_000;

fn pressed(window: SurfaceId, code: u32) -> DeviceEvent {
    let kind = PointerEventKind::Press {
        time: PRESSED_AT_MILLIS,
        button: code,
        serial: 9,
    };
    pointer_event(MOUSE, window, at(), &kind)
}

fn pressed_button(button: PointerButton) -> DeviceEvent {
    DeviceEvent::Button {
        pointer: MOUSE,
        button,
        state: PressState::Pressed,
        at: at(),
        time: InputTime(Duration::from_millis(u64::from(PRESSED_AT_MILLIS))),
        serial: InputSerial(9),
    }
}

#[test]
fn the_left_right_and_middle_buttons_are_primary_secondary_and_tertiary_and_others_other()
-> Result<(), TestError> {
    let window = issued_surface_id(0)?;
    assert_eq!(
        pressed(window, BTN_LEFT),
        pressed_button(PointerButton::Primary)
    );
    assert_eq!(
        pressed(window, BTN_RIGHT),
        pressed_button(PointerButton::Secondary)
    );
    assert_eq!(
        pressed(window, BTN_MIDDLE),
        pressed_button(PointerButton::Tertiary)
    );
    assert_eq!(
        pressed(window, BTN_SIDE),
        pressed_button(PointerButton::Other)
    );
    Ok(())
}

#[test]
fn a_release_carries_the_time_the_compositor_stamped_on_it() -> Result<(), TestError> {
    let window = issued_surface_id(0)?;
    let kind = PointerEventKind::Release {
        time: 250,
        button: BTN_LEFT,
        serial: 10,
    };
    let expected = DeviceEvent::Button {
        pointer: MOUSE,
        button: PointerButton::Primary,
        state: PressState::Released,
        at: at(),
        time: InputTime(Duration::from_millis(250)),
        serial: InputSerial(10),
    };
    assert_eq!(pointer_event(MOUSE, window, at(), &kind), expected);
    Ok(())
}

#[test]
fn a_scroll_reports_the_absolute_distance_along_each_axis_as_its_delta() -> Result<(), TestError> {
    let window = issued_surface_id(0)?;
    let scroll = |absolute| AxisScroll {
        absolute,
        ..AxisScroll::default()
    };
    let kind = PointerEventKind::Axis {
        time: 0,
        horizontal: scroll(3.0),
        vertical: scroll(-5.0),
        source: None,
    };
    let expected = DeviceEvent::Axis {
        pointer: MOUSE,
        at: at(),
        delta: Point::new(3.dp(), (-5).dp()),
    };
    assert_eq!(pointer_event(MOUSE, window, at(), &kind), expected);
    Ok(())
}

#[test]
fn an_input_serial_converts_back_to_wayland_and_a_wider_one_fails() -> Result<(), TestError> {
    assert_eq!(
        protocol_serial(input_serial(u32::MAX)).map_err(Error::from)?,
        ProtocolSerial::new(u32::MAX)
    );
    let wider = InputSerial(u64::from(u32::MAX) + 1);
    assert!(matches!(
        protocol_serial(wider),
        Err(DeviceError::ProtocolSerial(_))
    ));
    Ok(())
}
