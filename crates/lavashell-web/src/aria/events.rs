// SPDX-License-Identifier: GPL-3.0-only
use super::AriaShared;
use crate::animation_frames::AnimationFrames;
use crate::error::WebPlatformError;
use crate::listeners::{DomEvent, EventListener};
use crate::mirrors::DomMirrorStart;
use lavashell_web_host::{AriaAction, AriaActionKind};
use std::rc::Rc;
use web_sys::{Event, FocusEvent, KeyboardEvent, MouseEvent};

pub(super) fn install_listeners(
    start: &DomMirrorStart,
    shared: &Rc<AriaShared>,
    reposition_frame: &Rc<AnimationFrames>,
) -> Result<Vec<EventListener>, WebPlatformError> {
    let mut listeners = Vec::new();
    let container = shared.container.as_ref();

    let click_shared = Rc::clone(shared);
    let on_click_action = Rc::clone(&start.on_aria_action);
    listeners.push(EventListener::listen(
        container,
        DomEvent::Click,
        move |event: MouseEvent| {
            if let Some(node) = click_shared.node_for_event_target(event.target()) {
                on_click_action(AriaAction {
                    node,
                    kind: AriaActionKind::Click,
                });
            }
        },
    )?);

    let focus_shared = Rc::clone(shared);
    let on_focus = Rc::clone(&start.on_focus);
    let on_focus_action = Rc::clone(&start.on_aria_action);
    listeners.push(EventListener::listen_capture(
        container,
        DomEvent::Focus,
        move |event: FocusEvent| {
            if focus_shared.syncing_focus.get() {
                return;
            }
            if let Some(node) = focus_shared.node_for_event_target(event.target()) {
                on_focus();
                on_focus_action(AriaAction {
                    node,
                    kind: AriaActionKind::Focus,
                });
            }
        },
    )?);

    let blur_shared = Rc::clone(shared);
    let on_blur = Rc::clone(&start.on_blur);
    listeners.push(EventListener::listen_capture(
        container,
        DomEvent::Blur,
        move |event: FocusEvent| {
            if !blur_shared.syncing_focus.get() {
                on_blur(&event);
            }
        },
    )?);

    let on_key_down = Rc::clone(&start.on_key_down);
    listeners.push(EventListener::listen(
        container,
        DomEvent::KeyDown,
        move |event: KeyboardEvent| on_key_down(&event),
    )?);

    let on_key_up = Rc::clone(&start.on_key_up);
    listeners.push(EventListener::listen(
        container,
        DomEvent::KeyUp,
        move |event: KeyboardEvent| on_key_up(&event),
    )?);

    let canvas_focus_shared = Rc::clone(shared);
    let canvas_owns_focus = Rc::clone(&start.owns_focus);
    listeners.push(EventListener::listen(
        start.page.canvas().element(),
        DomEvent::Focus,
        move |_: FocusEvent| {
            if !canvas_focus_shared.syncing_focus.get() {
                canvas_focus_shared.sync_focus_on_canvas_focus(canvas_owns_focus.as_ref());
            }
        },
    )?);

    let label_focus_shared = Rc::clone(shared);
    let label_owns_focus = Rc::clone(&start.owns_focus);
    listeners.push(EventListener::listen_capture(
        start.page.document(),
        DomEvent::Focus,
        move |_: FocusEvent| {
            if !label_focus_shared.syncing_focus.get() {
                label_focus_shared.sync_text_control_label(label_owns_focus.as_ref());
            }
        },
    )?);

    let scroll_frame = Rc::clone(reposition_frame);
    listeners.push(EventListener::listen_capture(
        start.page.document(),
        DomEvent::Scroll,
        move |_: Event| schedule_reposition(&scroll_frame),
    )?);

    let resize_frame = Rc::clone(reposition_frame);
    listeners.push(EventListener::listen(
        start.page.window(),
        DomEvent::Resize,
        move |_: Event| schedule_reposition(&resize_frame),
    )?);

    Ok(listeners)
}

fn schedule_reposition(frame: &AnimationFrames) {
    if let Err(error) = frame.request() {
        log::debug!("cannot schedule ARIA bounds update: {error}");
    }
}
