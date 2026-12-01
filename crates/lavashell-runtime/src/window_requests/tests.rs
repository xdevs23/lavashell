// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::geometry::Point;
use lavashell_core::units::DpExt;
use lavashell_platform::{InputSerial, KeyPress, KeyboardDevice, PointerDevice, PointerPress};

const WINDOW: SurfaceId = SurfaceId::numbered(0);
const PRESS: PointerPress = PointerPress {
    pointer: PointerDevice(1),
    serial: InputSerial(4127),
};

#[test]
fn each_control_request_names_its_window_and_the_menu_opens_from_the_last_press() {
    let at = Point::new(212.dp(), 23.dp());
    let requests = [
        WindowRequest::SetMaximized(true),
        WindowRequest::Minimize,
        WindowRequest::SetFullscreen(false),
        WindowRequest::ShowMenu(at),
    ]
    .map(|request| route_window_request(WINDOW, request, Some(PRESS.into())));
    let expected = [
        WindowControlRequest::SetMaximized {
            surface: WINDOW,
            maximized: true,
        },
        WindowControlRequest::Minimize { surface: WINDOW },
        WindowControlRequest::SetFullscreen {
            surface: WINDOW,
            fullscreen: false,
        },
        WindowControlRequest::ShowMenu {
            surface: WINDOW,
            press: PRESS.into(),
            at,
        },
    ]
    .map(|control| Some(WindowRequestRoute::Platform(control)));
    assert_eq!(requests, expected);
}

#[test]
fn the_menu_does_not_open_without_a_press_on_the_window() {
    let menu = WindowRequest::ShowMenu(Point::new(1.dp(), 1.dp()));
    assert_eq!(route_window_request(WINDOW, menu, None), None);
}

#[test]
fn the_menu_opens_from_a_key_press_with_its_keyboard_and_serial() {
    let at = Point::new(8.dp(), 8.dp());
    let press = InputPress::Key(KeyPress {
        keyboard: KeyboardDevice(3),
        serial: InputSerial(52),
    });
    let menu = WindowControlRequest::ShowMenu {
        surface: WINDOW,
        press,
        at,
    };
    assert_eq!(
        route_window_request(WINDOW, WindowRequest::ShowMenu(at), Some(press)),
        Some(WindowRequestRoute::Platform(menu))
    );
}
