// SPDX-License-Identifier: GPL-3.0-only
use js_sys::{Array, Function, Reflect};
use lavashell_core::FlagSet;
use lavashell_web_host::{
    DeltaMode, DomTimestamp, KeyPhase, KeyboardInput, KeyboardModifier, KeyboardModifiers,
    PointerInput, PointerPhase, PointerSample, PointerType, UnknownDeltaMode, UnknownPointerType,
    WheelInput,
};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{KeyboardEvent, PointerEvent, WheelEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyTransition {
    Down,
    Up,
}

pub(crate) fn pointer_input(
    event: &PointerEvent,
    phase: PointerPhase,
    padding: (f64, f64),
) -> Result<(PointerInput, Vec<PointerSample>), UnknownPointerType> {
    let (pad_x, pad_y) = padding;
    let input = PointerInput {
        id: event.pointer_id(),
        device: event.pointer_type().parse::<PointerType>()?,
        phase,
        buttons: event.buttons(),
        x: event.offset_x() - pad_x,
        y: event.offset_y() - pad_y,
        time: DomTimestamp(event.time_stamp()),
    };
    let earlier = if phase == PointerPhase::Move {
        coalesced_samples(event, padding)
    } else {
        Vec::new()
    };
    Ok((input, earlier))
}

fn coalesced_samples(event: &PointerEvent, (pad_x, pad_y): (f64, f64)) -> Vec<PointerSample> {
    let Ok(getter) = Reflect::get(event.as_ref(), &JsValue::from_str("getCoalescedEvents")) else {
        return Vec::new();
    };
    let Ok(function) = getter.dyn_into::<Function>() else {
        return Vec::new();
    };
    let Ok(list) = function.call0(event.as_ref()) else {
        return Vec::new();
    };
    let Ok(array) = list.dyn_into::<Array>() else {
        return Vec::new();
    };
    let count = array.length();
    if count <= 1 {
        return Vec::new();
    }
    let mut samples = Vec::with_capacity(usize::try_from(count - 1).unwrap_or(0));
    for index in 0..(count - 1) {
        if let Ok(sample) = array.get(index).dyn_into::<PointerEvent>() {
            samples.push(PointerSample {
                x: sample.offset_x() - pad_x,
                y: sample.offset_y() - pad_y,
                time: DomTimestamp(sample.time_stamp()),
            });
        }
    }
    samples
}

pub(crate) fn wheel_input(
    event: &WheelEvent,
    (pad_x, pad_y): (f64, f64),
) -> Result<WheelInput, UnknownDeltaMode> {
    Ok(WheelInput {
        x: event.offset_x() - pad_x,
        y: event.offset_y() - pad_y,
        delta_x: event.delta_x(),
        delta_y: event.delta_y(),
        delta_mode: DeltaMode::try_from(event.delta_mode())?,
        control: event.ctrl_key(),
    })
}

pub(crate) fn keyboard_input(event: &KeyboardEvent, transition: KeyTransition) -> KeyboardInput {
    let phase = match (transition, event.repeat()) {
        (KeyTransition::Down, false) => KeyPhase::Pressed,
        (KeyTransition::Down, true) => KeyPhase::Repeated,
        (KeyTransition::Up, _) => KeyPhase::Released,
    };
    KeyboardInput {
        code: event.code(),
        key: event.key(),
        modifiers: KeyboardModifiers::new(
            (KeyboardModifier::ALL.into_iter())
                .filter(|modifier| event.get_modifier_state(modifier_key_value(*modifier))),
        ),
        phase,
        composing: event.is_composing(),
    }
}

// https://www.w3.org/TR/2025/REC-uievents-key-20250422/#keys-modifier
fn modifier_key_value(modifier: KeyboardModifier) -> &'static str {
    match modifier {
        KeyboardModifier::Shift => "Shift",
        KeyboardModifier::Control => "Control",
        KeyboardModifier::Alt => "Alt",
        KeyboardModifier::Meta => "Meta",
        KeyboardModifier::AltGraph => "AltGraph",
    }
}
