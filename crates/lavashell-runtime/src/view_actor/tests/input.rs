// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::observers::{HostKey, KeyboardFocus};
use crate::test_host::{FIELD_VIEWPORT, field_view, focus_field};
use lavashell_core::FlagSet;
use lavashell_core::geometry::{Axis, Point, Viewport};
use lavashell_core::keyboard::{Key, KeyStroke, Shortcut};
use lavashell_core::platform::{GestureThresholds, report_gestures};
use lavashell_core::prelude::Modifier;
use lavashell_core::ui::{DragInput, DragPhase, InputModifiers, PointerButton};
use lavashell_core::units::Density;
use lavashell_core::view::frame_into;
use lavashell_core::view::{InputEvent, View};
use lavashell_core::window::{
    ResizeEdge, WindowCapabilities, WindowControl, WindowRegion, WindowState,
};
use lavashell_platform::{
    AccessibilityRequest, ClipboardEvent, ClipboardRequest, DeviceEvent, FormatId, InputRequest,
    InputSerial, KeyAction, KeyboardDevice, PointerDevice, PointerPress, PressState, SurfaceEvent,
    WindowControlRequest,
};
use lavashell_test_fixtures::{NoText, RecordedScene, WithoutFailures, input_time_at_millis};
use std::cell::RefCell;

const POINTER: PointerDevice = PointerDevice(1);
const KEYBOARD: KeyboardDevice = KeyboardDevice(1);
const TYPED: u32 = 30;
const CONSUMED: u32 = 1;
const V: u32 = 47;
const KEY_SERIAL: InputSerial = InputSerial(21);
const PASTE: Shortcut = Shortcut::control(Key::Character('v'));

pub(super) fn pointer_enters(surface: SurfaceId) -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::PointerEnter {
        pointer: POINTER,
        surface,
        at: Point::default(),
    })
}

fn focus(surface: Option<SurfaceId>) -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::KeyboardFocus {
        keyboard: KEYBOARD,
        surface,
    })
}

fn key(code: u32, text: &str, action: KeyAction) -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::Key {
        keyboard: KEYBOARD,
        code,
        stroke: KeyStroke {
            key: None,
            text: Some(text.to_owned()),
        },
        action,
    })
}

fn hold_control() -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::Modifiers {
        keyboard: KEYBOARD,
        modifiers: InputModifiers {
            control: true,
            ..InputModifiers::default()
        },
    })
}

fn press_v() -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::Key {
        keyboard: KEYBOARD,
        code: V,
        stroke: KeyStroke {
            key: Some(Key::Character('v')),
            text: Some("v".to_owned()),
        },
        action: KeyAction::Pressed(KEY_SERIAL),
    })
}

fn offer_text() -> PlatformEvent {
    let formats = vec![FormatId("text/plain".into())];
    PlatformEvent::Clipboard(ClipboardEvent::SelectionOffered(formats))
}

fn press_primary(at: Point) -> PlatformEvent {
    primary_button(PressState::Pressed, at)
}

pub(super) fn primary_button(state: PressState, at: Point) -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::Button {
        pointer: POINTER,
        button: PointerButton::Primary,
        state,
        at,
        time: input_time_at_millis(0),
        serial: InputSerial(1),
    })
}

pub(super) fn pointer_moves(at: Point) -> PlatformEvent {
    PlatformEvent::Device(DeviceEvent::PointerMotion {
        pointer: POINTER,
        at,
    })
}

fn field_window(
    modifier: Modifier,
    received: &Rc<RefCell<Vec<Shortcut>>>,
) -> Result<SurfaceSetup, TestError> {
    let recorded = Rc::clone(received);
    let record = move |shortcut: Shortcut| {
        recorded.borrow_mut().push(shortcut);
        true
    };
    let mut view = field_view(modifier.on_key(record))?.view;
    focus_field(&mut view);
    let size = FIELD_VIEWPORT.size;
    let window = Window::new("editor", "test.app").size(size.width, size.height);
    Ok(SurfaceSetup::Window(window, Box::new(view)))
}

fn host_key(code: u32, action: KeyAction) -> Result<HostKey, IdsExhausted> {
    Ok(HostKey {
        surface: window_surface()?,
        code,
        action,
    })
}

fn window_focus_change(focused: bool) -> Result<KeyboardFocus, IdsExhausted> {
    Ok(KeyboardFocus {
        surface: window_surface()?,
        focused,
    })
}

fn sets_cursor(request: &PlatformRequest) -> bool {
    matches!(
        request,
        PlatformRequest::Input(InputRequest::SetCursor(POINTER, _))
    )
}

fn reads_the_clipboard(request: &PlatformRequest) -> bool {
    matches!(
        request,
        PlatformRequest::Clipboard(ClipboardRequest::Receive(..))
    )
}

fn begins_move(request: &PlatformRequest, window: SurfaceId) -> bool {
    matches!(
        request,
        PlatformRequest::WindowControl(WindowControlRequest::BeginMove {
            surface,
            press: PointerPress {
                pointer: POINTER,
                ..
            },
        }) if *surface == window
    )
}

fn begins_resize(request: &PlatformRequest, window: SurfaceId, edge: ResizeEdge) -> bool {
    matches!(
        request,
        PlatformRequest::WindowControl(WindowControlRequest::BeginResize {
            surface,
            press: PointerPress {
                pointer: POINTER,
                ..
            },
            edge: requested,
        }) if *surface == window && *requested == edge
    )
}

fn sets_window_focus(requests: &[PlatformRequest], surface: SurfaceId, focused: bool) -> bool {
    let window_focus = AccessibilityRequest::SetWindowFocus { surface, focused };
    (requests.iter()).any(|request| {
        matches!(request, PlatformRequest::Accessibility(request) if *request == window_focus)
    })
}

#[test]
fn a_pointer_that_enters_a_surface_gets_the_cursor_of_its_view() -> TestResult {
    let mut views = views_of(vec![window("window")], Capability::ALL)?;
    let requests = views.step([pointer_enters(window_surface()?)])?;
    assert!(requests.iter().any(sets_cursor));
    Ok(())
}

#[test]
fn a_pointer_over_a_surface_that_is_not_open_gets_no_cursor() -> TestResult {
    let mut views = views_of(vec![window("window")], Capability::ALL)?;
    let requests = views.step([pointer_enters(issued_surface_id(5)?)])?;
    assert!(!requests.iter().any(sets_cursor));
    Ok(())
}

#[test]
fn the_focus_observer_sees_each_surface_that_gains_or_loses_the_keyboard_focus() -> TestResult {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&changes);
    let mut setup = runtime_setup(vec![window("window")]);
    let observer = move |change: KeyboardFocus| recorded.borrow_mut().push(change);
    setup.observers.keyboard_focus = Some(Box::new(observer));
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    let window = window_surface()?;
    let gained = views.step([focus(Some(window))])?;
    let lost = views.step([focus(None)])?;
    let expected = [window_focus_change(true)?, window_focus_change(false)?];
    assert_eq!(*changes.borrow(), expected);
    assert!(sets_window_focus(&gained, window, true));
    assert!(sets_window_focus(&lost, window, false));
    Ok(())
}

#[test]
fn a_consumed_key_reaches_the_key_observer_but_not_the_view() -> TestResult {
    let keys = Rc::new(RefCell::new(Vec::new()));
    let typed = Rc::new(RefCell::new(Vec::new()));
    let (recorded_keys, recorded_text) = (Rc::clone(&keys), Rc::clone(&typed));
    let mut setup = runtime_setup(vec![window("window")]);
    let observer = move |key: HostKey| {
        recorded_keys.borrow_mut().push(key);
        key.code == CONSUMED
    };
    let filter = move |_: SurfaceId, input: InputEvent| {
        if let InputEvent::Text(text) = &input {
            recorded_text.borrow_mut().push(text.clone());
        }
        Some(input)
    };
    setup.observers.key = Some(Box::new(observer));
    setup.input_filter = Some(Box::new(filter));
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    views.play([
        focus(Some(window_surface()?)),
        key(TYPED, "a", KeyAction::Pressed(KEY_SERIAL)),
        key(TYPED, "a", KeyAction::Repeated),
        key(TYPED, "a", KeyAction::Released),
        key(CONSUMED, "b", KeyAction::Pressed(KEY_SERIAL)),
    ])?;
    let seen = [
        host_key(TYPED, KeyAction::Pressed(KEY_SERIAL))?,
        host_key(TYPED, KeyAction::Repeated)?,
        host_key(TYPED, KeyAction::Released)?,
        host_key(CONSUMED, KeyAction::Pressed(KEY_SERIAL))?,
    ];
    assert_eq!(*keys.borrow(), seen);
    assert_eq!(*typed.borrow(), ["a", "a"]);
    Ok(())
}

#[test]
fn a_key_without_keyboard_focus_is_not_shown_to_the_key_observer() -> TestResult {
    let keys = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&keys);
    let mut setup = runtime_setup(vec![window("window")]);
    let observer = move |key: HostKey| {
        recorded.borrow_mut().push(key);
        false
    };
    setup.observers.key = Some(Box::new(observer));
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    views.play([key(TYPED, "a", KeyAction::Pressed(KEY_SERIAL))])?;
    assert!(keys.borrow().is_empty());
    Ok(())
}

#[test]
fn a_paste_into_the_edited_field_reads_the_clipboard_instead_of_reaching_the_view() -> TestResult {
    let received = Rc::new(RefCell::new(Vec::new()));
    let field = field_window(Modifier::new(), &received)?;
    let mut views = views_of(vec![field], Capability::ALL)?;
    let paste = [
        offer_text(),
        focus(Some(window_surface()?)),
        hold_control(),
        press_v(),
    ];
    let requests = views.step(paste)?;
    assert!(requests.iter().any(reads_the_clipboard));
    assert!(received.borrow().is_empty());
    Ok(())
}

#[test]
fn a_paste_without_an_edited_field_reaches_the_view() -> TestResult {
    let received = Rc::new(RefCell::new(Vec::new()));
    let read_only =
        Modifier::new().semantics_with(|semantics| semantics.state.form.read_only = true);
    let field = field_window(read_only, &received)?;
    let mut views = views_of(vec![field], Capability::ALL)?;
    let paste = [
        offer_text(),
        focus(Some(window_surface()?)),
        hold_control(),
        press_v(),
    ];
    let requests = views.step(paste)?;
    assert!(!requests.iter().any(reads_the_clipboard));
    assert_eq!(*received.borrow(), [PASTE]);
    Ok(())
}

fn requests_of_a_press_dragged_across(
    whole_window: Modifier,
    offered: WindowControl,
) -> Result<(Vec<PlatformRequest>, bool), TestError> {
    let gestured = Rc::new(Cell::new(false));
    let seen = Rc::clone(&gestured);
    let size = Size::new(100.dp(), 100.dp());
    let mut view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        ui.spacer(size.width, size.height, whole_window.clone());
    });
    let viewport = Viewport::new(size, Density::ONE);
    (frame_into(
        &mut view,
        viewport,
        &mut NoText,
        &mut RecordedScene::default(),
    ))
    .without_failures()?;
    let window = Window::new("window", "test.app").size(size.width, size.height);
    let mut setup = runtime_setup(vec![SurfaceSetup::Window(window, Box::new(view))]);
    setup.drags.on_drag_source(move |_, _| {
        seen.set(true);
        None
    });
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    let origin = Point::new(10.dp(), 10.dp());
    let moved = Point::new(60.dp(), 60.dp());
    let configured = SurfaceEvent::Configured {
        width: None,
        height: None,
        token: None,
        window: Some(WindowState {
            capabilities: WindowCapabilities::new([offered]),
            ..WindowState::default()
        }),
    };
    let drag = [
        PlatformEvent::Surface(window_surface()?, configured),
        pointer_enters(window_surface()?),
        press_primary(origin),
        pointer_moves(moved),
    ];
    let requests = views.step(drag)?;
    Ok((requests, gestured.get()))
}

#[test]
fn a_press_that_begins_a_window_move_starts_no_drag_gesture() -> TestResult {
    let drag_region = Modifier::new().window_region(WindowRegion::Drag);
    let (requests, gestured) =
        requests_of_a_press_dragged_across(drag_region, WindowControl::Move)?;
    let surface = window_surface()?;
    assert!(requests.iter().any(|request| begins_move(request, surface)));
    assert!(!gestured);
    Ok(())
}

#[test]
fn a_press_that_begins_a_window_resize_starts_no_drag_gesture() -> TestResult {
    let frame = Modifier::new()
        .padding(20.dp())
        .window_region(WindowRegion::Frame);
    let (requests, gestured) = requests_of_a_press_dragged_across(frame, WindowControl::Resize)?;
    let surface = window_surface()?;
    assert!((requests.iter()).any(|request| begins_resize(request, surface, ResizeEdge::TopLeft)));
    assert!(!gestured);
    Ok(())
}

#[test]
fn an_input_sent_after_a_change_of_the_slop_is_handled_with_the_changed_slop() -> TestResult {
    let drags = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&drags);
    let size = Size::new(100.dp(), 100.dp());
    let mut view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        let recorded = Rc::clone(&recorded);
        let record = move |input: DragInput| {
            recorded.borrow_mut().push((input.phase, input.position.x));
        };
        let draggable_or_pressed = (Modifier::new().on_drag(Axis::Horizontal, record))
            .on_activate(|_activation_is_not_tested| {});
        ui.spacer(size.width, size.height, draggable_or_pressed);
    });
    let viewport = Viewport::new(size, Density::ONE);
    (frame_into(
        &mut view,
        viewport,
        &mut NoText,
        &mut RecordedScene::default(),
    ))
    .without_failures()?;
    let window = Window::new("window", "test.app").size(size.width, size.height);
    let mut views = views_of(
        vec![SurfaceSetup::Window(window, Box::new(view))],
        Capability::ALL,
    )?;
    let gestures = GestureThresholds {
        slop: 20.dp(),
        long_press: Duration::from_millis(500),
        double_press: Duration::from_millis(300),
    };
    let beyond_the_supplied_slop_only = Point::new(25.dp(), 10.dp());
    let beyond_the_changed_slop = Point::new(40.dp(), 10.dp());
    let reported = report_gestures(gestures).map(PlatformEvent::Local);
    views.play(reported.into_iter().chain([
        pointer_enters(window_surface()?),
        press_primary(Point::new(10.dp(), 10.dp())),
        pointer_moves(beyond_the_supplied_slop_only),
        pointer_moves(beyond_the_changed_slop),
    ]))?;
    let started = (DragPhase::Started, beyond_the_changed_slop.x);
    assert_eq!(*drags.borrow(), [started]);
    Ok(())
}
