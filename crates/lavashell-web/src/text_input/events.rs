// SPDX-License-Identifier: GPL-3.0-only
use super::TextInputTarget;
use super::controls::InputElement;
use crate::error::WebPlatformError;
use crate::listeners::{DomEvent, EventListener};
use crate::mirrors::DomMirrorStart;
use crate::overlay::is_active_element;
use lavashell_error_chain::message_chain;
use lavashell_web_host::{DefaultAction, InputType, TextareaEvent, TextareaState};
use std::rc::Rc;
use web_sys::{CompositionEvent, Event, FocusEvent, InputEvent, KeyboardEvent, MouseEvent};

pub(super) fn install_listeners(
    start: &DomMirrorStart,
    shared: &Rc<TextInputTarget>,
) -> Result<Vec<EventListener>, WebPlatformError> {
    let mut listeners = Vec::new();
    for input in shared.controls.both() {
        install_edit_listeners(&mut listeners, start, &input, shared)?;
        install_focus_and_key_listeners(&mut listeners, start, &input, shared)?;
    }
    install_canvas_focus_guard(&mut listeners, start, shared)?;
    install_anchor_tracking(&mut listeners, start, shared)?;
    Ok(listeners)
}

fn install_edit_listeners(
    listeners: &mut Vec<EventListener>,
    start: &DomMirrorStart,
    input: &InputElement,
    shared: &Rc<TextInputTarget>,
) -> Result<(), WebPlatformError> {
    let on_textarea = &start.on_textarea;
    let input_kind = input.kind();

    let on_before_input = Rc::clone(on_textarea);
    let before_input_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        input.as_event_target(),
        DomEvent::BeforeInput,
        move |event: InputEvent| {
            if before_input_shared.kind.get() == input_kind
                && let Ok(input_type) = event.input_type().parse::<InputType>()
                && on_before_input(TextareaEvent::BeforeInput(input_type)) == DefaultAction::Prevent
            {
                event.prevent_default();
            }
        },
    )?);

    listeners.push(listen_state(
        DomEvent::Input,
        input,
        shared,
        on_textarea,
        TextareaEvent::Input,
    )?);

    let on_selection_change = Rc::clone(on_textarea);
    let selection_shared = Rc::clone(shared);
    let selection_input = input.clone();
    listeners.push(EventListener::listen(
        input.as_event_target(),
        DomEvent::SelectionChange,
        move |_: Event| {
            if selection_shared.kind.get() == input_kind
                && is_active_element(
                    selection_shared.page.document(),
                    selection_input.as_element(),
                )
            {
                dispatch_read_state(
                    DomEvent::SelectionChange,
                    &selection_input,
                    on_selection_change.as_ref(),
                    TextareaEvent::SelectionChange,
                );
            }
        },
    )?);

    listeners.push(listen_state(
        DomEvent::CompositionStart,
        input,
        shared,
        on_textarea,
        TextareaEvent::CompositionStart,
    )?);
    listeners.push(listen_composition(
        DomEvent::CompositionUpdate,
        input,
        shared,
        on_textarea,
        |data, state| TextareaEvent::CompositionUpdate {
            data,
            textarea: state,
        },
    )?);
    listeners.push(listen_composition(
        DomEvent::CompositionEnd,
        input,
        shared,
        on_textarea,
        |data, state| TextareaEvent::CompositionEnd {
            data,
            textarea: state,
        },
    )?);

    Ok(())
}

fn install_focus_and_key_listeners(
    listeners: &mut Vec<EventListener>,
    start: &DomMirrorStart,
    input: &InputElement,
    shared: &Rc<TextInputTarget>,
) -> Result<(), WebPlatformError> {
    let target = input.as_event_target();
    let input_kind = input.kind();

    let on_key_down = Rc::clone(&start.on_key_down);
    let key_down_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        target,
        DomEvent::KeyDown,
        move |event: KeyboardEvent| {
            if key_down_shared.kind.get() == input_kind {
                on_key_down(&event);
            }
        },
    )?);

    let on_key_up = Rc::clone(&start.on_key_up);
    let key_up_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        target,
        DomEvent::KeyUp,
        move |event: KeyboardEvent| {
            if key_up_shared.kind.get() == input_kind {
                on_key_up(&event);
            }
        },
    )?);

    let on_focus = Rc::clone(&start.on_focus);
    let focus_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        target,
        DomEvent::Focus,
        move |_: FocusEvent| {
            if !focus_shared.refocusing.get() {
                on_focus();
            }
        },
    )?);

    let on_blur = Rc::clone(&start.on_blur);
    let blur_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        target,
        DomEvent::Blur,
        move |event: FocusEvent| {
            if !blur_shared.refocusing.get() {
                on_blur(&event);
            }
        },
    )?);

    Ok(())
}

fn install_canvas_focus_guard(
    listeners: &mut Vec<EventListener>,
    start: &DomMirrorStart,
    shared: &Rc<TextInputTarget>,
) -> Result<(), WebPlatformError> {
    let canvas = start.page.canvas().element();

    let mouse_down_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        canvas,
        DomEvent::MouseDown,
        move |event: MouseEvent| {
            if mouse_down_shared.session_active.get() {
                event.prevent_default();
                let active = mouse_down_shared.active_input();
                if !is_active_element(mouse_down_shared.page.document(), active.as_element()) {
                    mouse_down_shared.show_and_focus_active();
                }
            }
        },
    )?);

    let canvas_focus_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        canvas,
        DomEvent::Focus,
        move |_: FocusEvent| {
            if canvas_focus_shared.session_active.get() && !canvas_focus_shared.refocusing.get() {
                canvas_focus_shared.show_and_focus_active();
            }
        },
    )?);

    Ok(())
}

fn install_anchor_tracking(
    listeners: &mut Vec<EventListener>,
    start: &DomMirrorStart,
    shared: &Rc<TextInputTarget>,
) -> Result<(), WebPlatformError> {
    let scroll_shared = Rc::clone(shared);
    listeners.push(EventListener::listen_capture(
        start.page.document(),
        DomEvent::Scroll,
        move |_: Event| scroll_shared.place_anchor_if_active(),
    )?);

    let resize_shared = Rc::clone(shared);
    listeners.push(EventListener::listen(
        start.page.window(),
        DomEvent::Resize,
        move |_: Event| resize_shared.place_anchor_if_active(),
    )?);

    Ok(())
}

fn listen_state(
    dom_event: DomEvent,
    input: &InputElement,
    shared: &Rc<TextInputTarget>,
    on_textarea: &Rc<dyn Fn(TextareaEvent) -> DefaultAction>,
    build: impl Fn(TextareaState) -> TextareaEvent + 'static,
) -> Result<EventListener, WebPlatformError> {
    let on_textarea = Rc::clone(on_textarea);
    let shared = Rc::clone(shared);
    let input_kind = input.kind();
    let target_input = input.clone();
    EventListener::listen(input.as_event_target(), dom_event, move |_: Event| {
        if shared.kind.get() == input_kind {
            dispatch_read_state(dom_event, &target_input, on_textarea.as_ref(), &build);
        }
    })
}

fn listen_composition(
    dom_event: DomEvent,
    input: &InputElement,
    shared: &Rc<TextInputTarget>,
    on_textarea: &Rc<dyn Fn(TextareaEvent) -> DefaultAction>,
    build: impl Fn(Option<String>, TextareaState) -> TextareaEvent + 'static,
) -> Result<EventListener, WebPlatformError> {
    let on_textarea = Rc::clone(on_textarea);
    let shared = Rc::clone(shared);
    let input_kind = input.kind();
    let target_input = input.clone();
    EventListener::listen(
        input.as_event_target(),
        dom_event,
        move |event: CompositionEvent| {
            if shared.kind.get() == input_kind {
                let data = event.data();
                dispatch_read_state(dom_event, &target_input, on_textarea.as_ref(), |state| {
                    build(data, state)
                });
            }
        },
    )
}

fn dispatch_read_state(
    dom_event: DomEvent,
    input: &InputElement,
    on_textarea: &dyn Fn(TextareaEvent) -> DefaultAction,
    build: impl FnOnce(TextareaState) -> TextareaEvent,
) {
    match input.read_state() {
        Ok(state) => {
            if on_textarea(build(state)) == DefaultAction::Prevent {
                log::debug!("ignored default-action prevention on passive {dom_event} event");
            }
        }
        Err(error) => {
            log::debug!(
                "skipped {dom_event} because text input state could not be read: {}",
                message_chain(error)
            );
        }
    }
}
