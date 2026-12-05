// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_merge::merged;
use crate::{KeyboardMode, WatchId};
use accesskit::{NodeId, TreeId, TreeUpdate};
use lavashell_actor::Closed;
use lavashell_core::input_method::{FieldPresses, FieldText, SessionId, TextHints, TextSession};
use lavashell_core::view::Cursor;
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::issued_surface_id;

const MOUSE: PointerDevice = PointerDevice(1);
const PEN: PointerDevice = PointerDevice(2);

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("the mailbox is closed")]
    Closed(#[from] Closed),
    #[error("no more surface ids could be issued")]
    SurfaceIds(#[from] IdsExhausted),
}

fn set_cursor(pointer: PointerDevice, cursor: Cursor) -> PlatformRequest {
    PlatformRequest::Input(InputRequest::SetCursor(pointer, cursor))
}

fn cursor_of(request: &PlatformRequest) -> Option<(PointerDevice, Cursor)> {
    match request {
        PlatformRequest::Input(InputRequest::SetCursor(pointer, cursor)) => {
            Some((*pointer, *cursor))
        }
        _ => None,
    }
}

fn set_keyboard(surface: SurfaceId, mode: KeyboardMode) -> PlatformRequest {
    PlatformRequest::Panel(PanelRequest::SetKeyboard(surface, mode))
}

fn panel_request(request: &PlatformRequest) -> Option<PanelRequest> {
    match request {
        PlatformRequest::Panel(request) => Some(*request),
        _ => None,
    }
}

fn publish(surface: SurfaceId, focus: u64) -> PlatformRequest {
    let tree = TreeUpdate {
        nodes: Vec::new(),
        tree: None,
        tree_id: TreeId::ROOT,
        focus: NodeId(focus),
    };
    PlatformRequest::Accessibility(AccessibilityRequest::Publish {
        surface,
        tree: Box::new(tree),
    })
}

fn set_window_focus(surface: SurfaceId, focused: bool) -> PlatformRequest {
    PlatformRequest::Accessibility(AccessibilityRequest::SetWindowFocus { surface, focused })
}

fn accessibility(request: &PlatformRequest) -> Option<&AccessibilityRequest> {
    match request {
        PlatformRequest::Accessibility(request) => Some(request),
        _ => None,
    }
}

fn published_focus(request: &PlatformRequest) -> Option<(SurfaceId, NodeId)> {
    match accessibility(request)? {
        AccessibilityRequest::Publish { surface, tree } => Some((*surface, tree.focus)),
        AccessibilityRequest::SetWindowFocus { .. } => None,
    }
}

fn window_focus(request: &PlatformRequest) -> Option<(SurfaceId, bool)> {
    match accessibility(request)? {
        AccessibilityRequest::SetWindowFocus { surface, focused } => Some((*surface, *focused)),
        AccessibilityRequest::Publish { .. } => None,
    }
}

#[test]
fn a_cursor_replaces_the_waiting_cursor_of_its_pointer_only() -> Result<(), Closed> {
    let requests = [
        set_cursor(MOUSE, Cursor::Default),
        set_cursor(PEN, Cursor::Pointer),
        set_cursor(MOUSE, Cursor::Text),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(cursor_of).collect();
    let expected = [Some((PEN, Cursor::Pointer)), Some((MOUSE, Cursor::Text))];
    assert_eq!(taken, expected);
    Ok(())
}

#[test]
fn a_cursor_after_another_request_keeps_its_place() -> Result<(), Closed> {
    let requests = [
        set_cursor(MOUSE, Cursor::Text),
        PlatformRequest::Lock(SessionLockRequest::Lock),
        set_cursor(MOUSE, Cursor::Default),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(cursor_of).collect();
    let expected = [
        Some((MOUSE, Cursor::Text)),
        None,
        Some((MOUSE, Cursor::Default)),
    ];
    assert_eq!(taken, expected);
    Ok(())
}

#[test]
fn a_panel_keyboard_mode_replaces_the_waiting_mode_of_its_surface_only() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let other_surface = issued_surface_id(2)?;
    let requests = [
        set_keyboard(surface, KeyboardMode::OnDemand),
        set_keyboard(other_surface, KeyboardMode::OnDemand),
        set_keyboard(surface, KeyboardMode::Off),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(panel_request).collect();
    let expected = [
        Some(PanelRequest::SetKeyboard(
            other_surface,
            KeyboardMode::OnDemand,
        )),
        Some(PanelRequest::SetKeyboard(surface, KeyboardMode::Off)),
    ];
    assert_eq!(taken, expected);
    Ok(())
}

#[test]
fn an_accessibility_tree_replaces_the_waiting_tree_of_its_surface_only() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let other_surface = issued_surface_id(2)?;
    let requests = [
        publish(surface, 10),
        publish(other_surface, 20),
        publish(surface, 11),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(published_focus).collect();
    let expected = [
        Some((other_surface, NodeId(20))),
        Some((surface, NodeId(11))),
    ];
    assert_eq!(taken, expected);
    Ok(())
}

#[test]
fn a_window_focus_replaces_the_waiting_focus_of_its_surface_only() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let other_surface = issued_surface_id(2)?;
    let requests = [
        set_window_focus(surface, true),
        set_window_focus(other_surface, true),
        set_window_focus(surface, false),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(window_focus).collect();
    assert_eq!(taken, [Some((other_surface, true)), Some((surface, false))]);
    Ok(())
}

fn frame_demand(request: &PlatformRequest) -> Option<(SurfaceId, FrameDemand)> {
    match request {
        PlatformRequest::FrameDemand(surface, demand) => Some((*surface, *demand)),
        _ => None,
    }
}

#[test]
fn a_frame_demand_replaces_the_waiting_demand_for_the_same_surface_only() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let other_surface = issued_surface_id(2)?;
    let requests = [
        PlatformRequest::FrameDemand(surface, FrameDemand::Wanted),
        PlatformRequest::FrameDemand(other_surface, FrameDemand::Wanted),
        PlatformRequest::FrameDemand(surface, FrameDemand::Idle),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(frame_demand).collect();
    let expected = [
        Some((other_surface, FrameDemand::Wanted)),
        Some((surface, FrameDemand::Idle)),
    ];
    assert_eq!(taken, expected);
    Ok(())
}

#[test]
fn every_other_request_builds_on_in_order() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let requests = [
        PlatformRequest::Lock(SessionLockRequest::Lock),
        PlatformRequest::Watch(WatchRequest::Resume(WatchId(1))),
        PlatformRequest::Watch(WatchRequest::Resume(WatchId(1))),
        PlatformRequest::Surface(SurfaceRequest::Destroy(surface)),
        PlatformRequest::Lock(SessionLockRequest::Unlock),
    ];
    let taken = merged(requests)?;
    assert!(
        matches!(
            taken.as_slice(),
            [
                PlatformRequest::Lock(SessionLockRequest::Lock),
                PlatformRequest::Watch(WatchRequest::Resume(WatchId(1))),
                PlatformRequest::Watch(WatchRequest::Resume(WatchId(1))),
                PlatformRequest::Surface(SurfaceRequest::Destroy(destroyed)),
                PlatformRequest::Lock(SessionLockRequest::Unlock),
            ] if *destroyed == surface
        ),
        "{taken:?}"
    );
    Ok(())
}

fn set_text_session(surface: SurfaceId, id: u64) -> PlatformRequest {
    let session = TextSession {
        id: SessionId(id),
        presses: FieldPresses::default(),
        hints: TextHints::default(),
        multiline: false,
        text: FieldText::Unknown,
        caret_rect: None,
    };
    PlatformRequest::TextInput(TextInputRequest {
        surface,
        session: Some(session),
    })
}

fn text_session_of(request: &PlatformRequest) -> Option<(SurfaceId, Option<SessionId>)> {
    match request {
        PlatformRequest::TextInput(TextInputRequest { surface, session }) => {
            Some((*surface, session.as_ref().map(|session| session.id)))
        }
        _ => None,
    }
}

#[test]
fn a_text_session_replaces_the_waiting_session_of_its_surface_only() -> Result<(), TestError> {
    let surface = issued_surface_id(1)?;
    let other_surface = issued_surface_id(2)?;
    let requests = [
        set_text_session(surface, 1),
        set_text_session(other_surface, 2),
        PlatformRequest::TextInput(TextInputRequest {
            surface,
            session: None,
        }),
    ];
    let taken: Vec<_> = merged(requests)?.iter().map(text_session_of).collect();
    assert_eq!(
        taken,
        [
            Some((other_surface, Some(SessionId(2)))),
            Some((surface, None))
        ]
    );
    Ok(())
}
