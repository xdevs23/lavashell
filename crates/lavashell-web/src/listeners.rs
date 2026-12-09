// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use lavashell_error_chain::message_chain;
use std::any;
use std::fmt;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{AddEventListenerOptions, Event, EventTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DomEvent {
    PointerDown,
    PointerMove,
    PointerUp,
    PointerCancel,
    PointerLeave,
    Wheel,
    KeyDown,
    KeyUp,
    Focus,
    Blur,
    Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DefaultHandling {
    MayPrevent,
    LeavesAlone,
}

impl DomEvent {
    // https://www.w3.org/TR/2026/REC-pointerevents3-20260630/#pointer-event-types
    // https://www.w3.org/TR/2026/WD-uievents-20260210/#events-wheelevents
    // https://www.w3.org/TR/2026/WD-uievents-20260210/#events-keyboard-types
    // https://www.w3.org/TR/2026/WD-uievents-20260210/#events-focus-types
    // https://drafts.csswg.org/cssom-view/#mediaquerylist
    fn name(self) -> &'static str {
        match self {
            Self::PointerDown => "pointerdown",
            Self::PointerMove => "pointermove",
            Self::PointerUp => "pointerup",
            Self::PointerCancel => "pointercancel",
            Self::PointerLeave => "pointerleave",
            Self::Wheel => "wheel",
            Self::KeyDown => "keydown",
            Self::KeyUp => "keyup",
            Self::Focus => "focus",
            Self::Blur => "blur",
            Self::Change => "change",
        }
    }

    fn default_handling(self) -> DefaultHandling {
        match self {
            Self::Wheel | Self::KeyDown | Self::KeyUp => DefaultHandling::MayPrevent,
            Self::PointerDown
            | Self::PointerMove
            | Self::PointerUp
            | Self::PointerCancel
            | Self::PointerLeave
            | Self::Focus
            | Self::Blur
            | Self::Change => DefaultHandling::LeavesAlone,
        }
    }
}

impl fmt::Display for DomEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Debug, thiserror::Error)]
enum ListenerFailure {
    #[error("the {event} listener received an event that is not a {interface}")]
    UnexpectedInterface {
        event: DomEvent,
        interface: &'static str,
    },
    #[error("the {event} listener cannot be removed")]
    Remove {
        event: DomEvent,
        #[source]
        cause: JsException,
    },
}

pub(crate) struct EventListener {
    target: EventTarget,
    event: DomEvent,
    callback: Closure<dyn FnMut(Event)>,
}

impl EventListener {
    pub(crate) fn listen<E: JsCast>(
        target: &EventTarget,
        event: DomEvent,
        mut handle: impl FnMut(E) + 'static,
    ) -> Result<Self, WebPlatformError> {
        let callback = Closure::new(move |received: Event| match received.dyn_into::<E>() {
            Ok(typed) => handle(typed),
            Err(_) => log::warn!(
                "{}",
                message_chain(ListenerFailure::UnexpectedInterface {
                    event,
                    interface: any::type_name::<E>(),
                })
            ),
        });
        let options = AddEventListenerOptions::new();
        options.set_passive(event.default_handling() == DefaultHandling::LeavesAlone);
        target
            .add_event_listener_with_callback_and_add_event_listener_options(
                event.name(),
                callback.as_ref().unchecked_ref(),
                &options,
            )
            .map_err(|thrown| WebPlatformError::Listen {
                event,
                cause: JsException::from(thrown),
            })?;
        Ok(Self {
            target: target.clone(),
            event,
            callback,
        })
    }
}

impl Drop for EventListener {
    fn drop(&mut self) {
        let removed = self.target.remove_event_listener_with_callback(
            self.event.name(),
            self.callback.as_ref().unchecked_ref(),
        );
        if let Err(thrown) = removed {
            log::warn!(
                "{}",
                message_chain(ListenerFailure::Remove {
                    event: self.event,
                    cause: JsException::from(thrown),
                })
            );
        }
    }
}
