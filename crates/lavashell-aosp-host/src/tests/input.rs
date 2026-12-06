// SPDX-License-Identifier: GPL-3.0-only
use super::motion::{down, finger, holding, hovering, mouse, pen, press, release, up};
use crate::input::{
    HistoricalPositions, MotionEvent, MotionTranslator, MouseAction, PixelPosition, ShownSurface,
    TouchAction, TouchPointer, TouchPositions,
};
use crate::tests::TestError;
use lavashell_core::geometry::{PixelScale, Point, ScaledViewport, Size, Viewport};
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::{PointerButton, PointerKind, TouchId};
use lavashell_core::units::{Density, DpExt, Px};
use lavashell_core::view::TouchSample;
use lavashell_ids::IdsExhausted;
use lavashell_platform::{
    DeviceEvent, InputSerial, MovingTouch, OutputId, PointerDevice, PressState, TouchFrame,
    TouchMotion,
};
use lavashell_test_fixtures::{input_time_at_millis, issued_surface_id};

mod scroll_wheel;
mod touch_seats;

const OUTPUT: OutputId = OutputId(2);
const MOUSE: PointerDevice = PointerDevice(2);
const SCREEN: i64 = 3;
const VIRTUAL_TABLET: i64 = -1;

fn surface() -> Result<SurfaceId, IdsExhausted> {
    issued_surface_id(1)
}

fn shown(density: Density) -> Result<ShownSurface, IdsExhausted> {
    let scaled_viewport = ScaledViewport {
        viewport: Viewport::new(Size::new(100.dp(), 100.dp()), density),
        scale: PixelScale::SQUARE,
    };
    Ok(ShownSurface {
        id: surface()?,
        scaled_viewport,
    })
}

fn translate(
    recorded: Vec<MotionEvent>,
    density: Density,
) -> Result<Vec<DeviceEvent>, IdsExhausted> {
    let shown = shown(density)?;
    let mut translator = MotionTranslator::new(OUTPUT);
    Ok((recorded.into_iter().zip(1..))
        .flat_map(|(event, serial)| {
            translator.translate(event, InputSerial(serial), Some(shown), None)
        })
        .collect())
}

fn sample(seat: i64, point: i32, kind: PointerKind, at: Point, millis: u64) -> TouchSample {
    TouchSample {
        id: TouchId { seat, point },
        at,
        kind,
        time: input_time_at_millis(millis),
    }
}

fn on_screen(point: i32) -> TouchId {
    TouchId {
        seat: SCREEN,
        point,
    }
}

fn finger_at(point: i32, x: f64, y: f64, millis: u64) -> TouchSample {
    sample(SCREEN, point, PointerKind::Finger, at(x, y), millis)
}

fn positions(millis: u64, pointers: Vec<TouchPointer>) -> TouchPositions {
    TouchPositions {
        time: input_time_at_millis(millis),
        pointers,
    }
}

fn historical(millis: u64, positions: &[(f64, f64)]) -> HistoricalPositions {
    let positions = (positions.iter())
        .map(|&(x, y)| PixelPosition {
            x: Px::new(x),
            y: Px::new(y),
        })
        .collect();
    HistoricalPositions {
        time: input_time_at_millis(millis),
        positions,
    }
}

fn moving(point: i32, kind: PointerKind) -> MovingTouch {
    MovingTouch {
        id: on_screen(point),
        kind,
    }
}

fn frame(millis: u64, positions: &[(f64, f64)]) -> TouchFrame {
    TouchFrame {
        time: input_time_at_millis(millis),
        positions: positions.iter().map(|&(x, y)| at(x, y)).collect(),
    }
}

fn moved(touches: Vec<MovingTouch>, earlier: Vec<TouchFrame>, latest: TouchFrame) -> DeviceEvent {
    DeviceEvent::TouchMotion(vec![TouchMotion {
        touches,
        earlier,
        latest,
    }])
}

fn move_to(current: TouchPositions) -> TouchAction {
    TouchAction::Move {
        history: Vec::new(),
        current,
    }
}

fn at(x: f64, y: f64) -> Point {
    Point::new(x.dp(), y.dp())
}

fn enter(x: f64, y: f64) -> Result<DeviceEvent, IdsExhausted> {
    Ok(DeviceEvent::PointerEnter {
        pointer: MOUSE,
        surface: surface()?,
        at: at(x, y),
    })
}

fn motion(x: f64, y: f64) -> DeviceEvent {
    DeviceEvent::PointerMotion {
        pointer: MOUSE,
        at: at(x, y),
    }
}

fn leave() -> DeviceEvent {
    DeviceEvent::PointerLeave { pointer: MOUSE }
}

fn button(
    millis: u64,
    button: PointerButton,
    state: PressState,
    at: Point,
    serial: u64,
) -> DeviceEvent {
    DeviceEvent::Button {
        pointer: MOUSE,
        button,
        state,
        at,
        time: input_time_at_millis(millis),
        serial: InputSerial(serial),
    }
}

#[test]
fn a_tap_goes_down_moves_and_goes_up_with_the_dp_position_and_time_of_each_event()
-> Result<(), TestError> {
    let current = positions(16, vec![finger(0, 24.0, 42.0)]);
    let recorded = vec![
        MotionEvent::touch(SCREEN, down(4, finger(0, 20.0, 40.0))),
        MotionEvent::touch(SCREEN, move_to(current)),
        MotionEvent::touch(SCREEN, up(20, finger(0, 24.0, 42.0))),
    ];
    let expected = [
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(0, 10.0, 20.0, 4),
        },
        moved(
            vec![moving(0, PointerKind::Finger)],
            Vec::new(),
            frame(16, &[(12.0, 21.0)]),
        ),
        DeviceEvent::TouchUp(finger_at(0, 12.0, 21.0, 20)),
    ];
    assert_eq!(
        translate(recorded, Density::from_ratio(2.0, 1.0)?)?,
        expected
    );
    Ok(())
}

#[test]
fn a_two_finger_gesture_lifts_the_first_finger_while_the_second_moves_on() -> Result<(), TestError>
{
    let current = positions(16, vec![finger(0, 12.0, 10.0), finger(1, 48.0, 10.0)]);
    let recorded = vec![
        MotionEvent::touch(SCREEN, down(4, finger(0, 10.0, 10.0))),
        MotionEvent::touch(SCREEN, down(4, finger(1, 50.0, 10.0))),
        MotionEvent::touch(SCREEN, move_to(current)),
        MotionEvent::touch(SCREEN, up(20, finger(0, 12.0, 10.0))),
        MotionEvent::touch(SCREEN, up(20, finger(1, 48.0, 10.0))),
    ];
    let expected = [
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(0, 10.0, 10.0, 4),
        },
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(1, 50.0, 10.0, 4),
        },
        moved(
            vec![
                moving(0, PointerKind::Finger),
                moving(1, PointerKind::Finger),
            ],
            Vec::new(),
            frame(16, &[(12.0, 10.0), (48.0, 10.0)]),
        ),
        DeviceEvent::TouchUp(finger_at(0, 12.0, 10.0, 20)),
        DeviceEvent::TouchUp(finger_at(1, 48.0, 10.0, 20)),
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_batched_move_reports_every_touch_at_each_time_oldest_first() -> Result<(), TestError> {
    let batched = TouchAction::Move {
        history: vec![
            historical(8, &[(11.0, 10.0), (49.0, 10.0)]),
            historical(12, &[(12.0, 11.0), (48.0, 11.0)]),
        ],
        current: positions(16, vec![finger(0, 13.0, 12.0), finger(1, 47.0, 12.0)]),
    };
    let recorded = vec![
        MotionEvent::touch(SCREEN, down(4, finger(0, 10.0, 10.0))),
        MotionEvent::touch(SCREEN, down(4, finger(1, 50.0, 10.0))),
        MotionEvent::touch(SCREEN, batched),
    ];
    let expected = [
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(0, 10.0, 10.0, 4),
        },
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(1, 50.0, 10.0, 4),
        },
        moved(
            vec![
                moving(0, PointerKind::Finger),
                moving(1, PointerKind::Finger),
            ],
            vec![
                frame(8, &[(11.0, 10.0), (49.0, 10.0)]),
                frame(12, &[(12.0, 11.0), (48.0, 11.0)]),
            ],
            frame(16, &[(13.0, 12.0), (47.0, 12.0)]),
        ),
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_cancel_ends_every_finger_that_is_down_and_a_pointer_cancel_ends_one() -> Result<(), TestError>
{
    let recorded = vec![
        MotionEvent::touch(SCREEN, down(4, finger(0, 10.0, 10.0))),
        MotionEvent::touch(SCREEN, down(4, finger(1, 50.0, 10.0))),
        MotionEvent::touch(SCREEN, down(4, finger(2, 90.0, 10.0))),
        MotionEvent::touch(SCREEN, TouchAction::Cancel(vec![2])),
        MotionEvent::touch(SCREEN, TouchAction::Cancel(vec![0, 1])),
    ];
    let expected = [
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(0, 10.0, 10.0, 4),
        },
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(1, 50.0, 10.0, 4),
        },
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(2, 90.0, 10.0, 4),
        },
        DeviceEvent::TouchCancel(on_screen(2)),
        DeviceEvent::TouchCancel(on_screen(0)),
        DeviceEvent::TouchCancel(on_screen(1)),
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn each_pointer_of_a_gesture_has_the_kind_of_its_tool() -> Result<(), TestError> {
    let current = positions(16, vec![finger(0, 12.0, 10.0), pen(1, 48.0, 10.0)]);
    let recorded = vec![
        MotionEvent::touch(SCREEN, down(4, finger(0, 10.0, 10.0))),
        MotionEvent::touch(SCREEN, down(4, pen(1, 50.0, 10.0))),
        MotionEvent::touch(SCREEN, move_to(current)),
    ];
    let expected = [
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(0, 10.0, 10.0, 4),
        },
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: sample(SCREEN, 1, PointerKind::Pen, at(50.0, 10.0), 4),
        },
        moved(
            vec![moving(0, PointerKind::Finger), moving(1, PointerKind::Pen)],
            Vec::new(),
            frame(16, &[(12.0, 10.0), (48.0, 10.0)]),
        ),
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn two_devices_keep_apart_their_pointers_of_the_same_id() -> Result<(), TestError> {
    let recorded = vec![
        MotionEvent::touch(SCREEN, down(4, finger(0, 10.0, 10.0))),
        MotionEvent::touch(VIRTUAL_TABLET, down(4, pen(0, 50.0, 50.0))),
        MotionEvent::touch(SCREEN, up(20, finger(0, 10.0, 10.0))),
    ];
    let expected = [
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: finger_at(0, 10.0, 10.0, 4),
        },
        DeviceEvent::TouchDown {
            surface: surface()?,
            sample: sample(VIRTUAL_TABLET, 0, PointerKind::Pen, at(50.0, 50.0), 4),
        },
        DeviceEvent::TouchUp(finger_at(0, 10.0, 10.0, 20)),
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_mouse_dragged_outside_the_surface_leaves_it_after_the_release() -> Result<(), TestError> {
    let recorded = vec![
        mouse(MouseAction::Move(hovering(5.0, 5.0))),
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        mouse(press(20, holding(10.0, 10.0), PointerButton::Primary)),
        mouse(MouseAction::Move(holding(150.0, 20.0))),
        mouse(release(40, hovering(150.0, 20.0), PointerButton::Primary)),
        mouse(MouseAction::Move(hovering(30.0, 30.0))),
    ];
    let expected = [
        enter(5.0, 5.0)?,
        motion(10.0, 10.0),
        button(
            20,
            PointerButton::Primary,
            PressState::Pressed,
            at(10.0, 10.0),
            3,
        ),
        motion(150.0, 20.0),
        button(
            40,
            PointerButton::Primary,
            PressState::Released,
            at(150.0, 20.0),
            5,
        ),
        leave(),
        enter(30.0, 30.0)?,
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_mouse_click_inside_the_surface_neither_leaves_nor_enters_it_again() -> Result<(), TestError> {
    let recorded = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        mouse(press(20, holding(10.0, 10.0), PointerButton::Secondary)),
        mouse(release(30, hovering(10.0, 10.0), PointerButton::Secondary)),
        mouse(press(40, holding(10.0, 10.0), PointerButton::Other)),
        mouse(release(50, hovering(10.0, 10.0), PointerButton::Other)),
        mouse(MouseAction::Move(hovering(12.0, 10.0))),
        mouse(MouseAction::Exit),
    ];
    let expected = [
        enter(10.0, 10.0)?,
        button(
            20,
            PointerButton::Secondary,
            PressState::Pressed,
            at(10.0, 10.0),
            2,
        ),
        button(
            30,
            PointerButton::Secondary,
            PressState::Released,
            at(10.0, 10.0),
            3,
        ),
        button(
            40,
            PointerButton::Other,
            PressState::Pressed,
            at(10.0, 10.0),
            4,
        ),
        button(
            50,
            PointerButton::Other,
            PressState::Released,
            at(10.0, 10.0),
            5,
        ),
        motion(12.0, 10.0),
        leave(),
    ];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn a_mouse_cancel_leaves_the_surface_and_keeps_the_mouse() -> Result<(), TestError> {
    let recorded = vec![
        mouse(MouseAction::Move(hovering(10.0, 10.0))),
        mouse(MouseAction::Cancel),
        mouse(MouseAction::Move(hovering(20.0, 20.0))),
    ];
    let expected = [enter(10.0, 10.0)?, leave(), enter(20.0, 20.0)?];
    assert_eq!(translate(recorded, Density::ONE)?, expected);
    Ok(())
}

#[test]
fn the_first_mouse_event_after_the_surface_is_shown_enters_it() -> Result<(), TestError> {
    let mut translator = MotionTranslator::new(OUTPUT);
    let moved = mouse(MouseAction::Move(hovering(10.0, 10.0)));
    assert_eq!(translator.translate(moved, InputSerial(1), None, None), []);
    let pressed = mouse(press(20, holding(10.0, 10.0), PointerButton::Primary));
    let expected = [
        enter(10.0, 10.0)?,
        button(
            20,
            PointerButton::Primary,
            PressState::Pressed,
            at(10.0, 10.0),
            2,
        ),
    ];
    assert_eq!(
        translator.translate(pressed, InputSerial(2), Some(shown(Density::ONE)?), None),
        expected
    );
    Ok(())
}

#[test]
fn the_mouse_of_each_screen_is_a_device_of_its_own_and_enters_the_surface_on_its_own()
-> Result<(), TestError> {
    let moved = || mouse(MouseAction::Move(hovering(10.0, 10.0)));
    let surface_shown = shown(Density::ONE)?;
    let entering = |output| {
        MotionTranslator::new(output).translate(moved(), InputSerial(1), Some(surface_shown), None)
    };
    let [first, second] = [OutputId(1), OutputId(2)].map(entering);
    assert!(matches!(
        first.as_slice(),
        [DeviceEvent::PointerEnter { .. }]
    ));
    assert!(matches!(
        second.as_slice(),
        [DeviceEvent::PointerEnter { .. }]
    ));
    assert_ne!(first, second);
    Ok(())
}
