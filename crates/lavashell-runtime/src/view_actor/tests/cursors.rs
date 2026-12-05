// SPDX-License-Identifier: GPL-3.0-only
use super::frames::{composed, start_frame};
use super::input::pointer_enters;
use super::*;
use crate::scheduler::FrameKind;
use lavashell_core::frame::FrameTime;
use lavashell_core::prelude::Modifier;
use lavashell_core::reactive::State;
use lavashell_core::view::Cursor;
use lavashell_platform::{DeviceEvent, InputRequest, PointerDevice};

const POINTER: PointerDevice = PointerDevice(1);

fn window_showing(cursor: &State<Cursor>) -> SurfaceSetup {
    let shown = cursor.clone();
    let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        let area = Modifier::new().cursor(shown.get());
        ui.spacer(100.dp(), 100.dp(), area);
    });
    let window = Window::new("window", "test.app").size(100.dp(), 100.dp());
    SurfaceSetup::Window(window, Box::new(view))
}

fn views_showing(cursor: &State<Cursor>) -> Result<Views, TestError> {
    composed(runtime_setup(vec![window_showing(cursor)]))
}

fn requested_cursors(requests: &[PlatformRequest]) -> Vec<Cursor> {
    (requests.iter())
        .filter_map(|request| match request {
            PlatformRequest::Input(InputRequest::SetCursor(POINTER, cursor)) => Some(*cursor),
            _ => None,
        })
        .collect()
}

fn cursors_after_frame(views: &mut Views, sequence: u64) -> Result<Vec<Cursor>, TestError> {
    let time = FrameTime {
        sequence,
        ..FrameTime::default()
    };
    start_frame(views, FrameKind::Compose, time)?;
    Ok(requested_cursors(&views.requests.take_arrived()?))
}

#[test]
fn a_cursor_that_changes_under_a_resting_pointer_is_requested_once_after_the_next_frame()
-> TestResult {
    let cursor = State::new(Cursor::Text);
    let mut views = views_showing(&cursor)?;
    let _requests_of_the_first_frame = views.requests.take_arrived()?;
    let entered = requested_cursors(&views.step([pointer_enters(window_surface()?)])?);
    assert_eq!(entered, [Cursor::Text]);
    assert_eq!(cursors_after_frame(&mut views, 1)?, []);
    cursor.set(Cursor::Default);
    assert_eq!(cursors_after_frame(&mut views, 2)?, [Cursor::Default]);
    assert_eq!(cursors_after_frame(&mut views, 3)?, []);
    Ok(())
}

#[test]
fn a_frame_requests_no_cursor_for_a_pointer_that_never_entered_or_left_the_surface() -> TestResult {
    let cursor = State::new(Cursor::Text);
    let mut views = views_showing(&cursor)?;
    assert_eq!(requested_cursors(&views.requests.take_arrived()?), []);
    cursor.set(Cursor::Default);
    assert_eq!(cursors_after_frame(&mut views, 1)?, []);
    let left = PlatformEvent::Device(DeviceEvent::PointerLeave { pointer: POINTER });
    let _cursor_requested_on_entry = views.step([pointer_enters(window_surface()?), left])?;
    cursor.set(Cursor::Pointer);
    assert_eq!(cursors_after_frame(&mut views, 2)?, []);
    Ok(())
}
