// SPDX-License-Identifier: GPL-3.0-only
use crate::input::{
    Motion, MotionEvent, MouseAction, MousePosition, TouchAction, TouchPointer, TouchPositions,
};
use lavashell_core::ui::{PointerButton, PointerKind};
use lavashell_core::units::Px;
use lavashell_core::view::fixture::input_time_at_millis;
use lavashell_platform::PressState;

pub(super) fn finger(id: i32, x: f64, y: f64) -> TouchPointer {
    pointer(id, PointerKind::Finger, x, y)
}

pub(super) fn pen(id: i32, x: f64, y: f64) -> TouchPointer {
    pointer(id, PointerKind::Pen, x, y)
}

pub(super) fn down(millis: u64, pointer: TouchPointer) -> TouchAction {
    TouchAction::Down {
        time: input_time_at_millis(millis),
        pointer,
    }
}

pub(super) fn up(millis: u64, pointer: TouchPointer) -> TouchAction {
    TouchAction::Up {
        time: input_time_at_millis(millis),
        pointer,
    }
}

pub(super) fn moves(millis: u64, pointer: TouchPointer) -> TouchAction {
    TouchAction::Move {
        history: Vec::new(),
        current: TouchPositions {
            time: input_time_at_millis(millis),
            pointers: vec![pointer],
        },
    }
}

fn pointer(id: i32, kind: PointerKind, x: f64, y: f64) -> TouchPointer {
    TouchPointer {
        id,
        kind,
        x: Px::new(x),
        y: Px::new(y),
    }
}

pub(super) fn mouse(action: MouseAction) -> MotionEvent {
    MotionEvent(Motion::Mouse(action))
}

pub(super) fn hovering(x: f64, y: f64) -> MousePosition {
    position(x, y, false)
}

pub(super) fn holding(x: f64, y: f64) -> MousePosition {
    position(x, y, true)
}

fn position(x: f64, y: f64, held: bool) -> MousePosition {
    MousePosition {
        x: Px::new(x),
        y: Px::new(y),
        held,
    }
}

pub(super) fn press(millis: u64, position: MousePosition, button: PointerButton) -> MouseAction {
    MouseAction::Button {
        position,
        button,
        state: PressState::Pressed,
        time: input_time_at_millis(millis),
    }
}

pub(super) fn release(millis: u64, position: MousePosition, button: PointerButton) -> MouseAction {
    MouseAction::Button {
        position,
        button,
        state: PressState::Released,
        time: input_time_at_millis(millis),
    }
}
