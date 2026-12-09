// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{OverlayKind, WebPlatformError};
use crate::js_exception::JsException;
use crate::listeners::EventListener;
use crate::mirrors::{DomMirror, DomMirrorStart, StartedMirror, WebExtensions};
use crate::overlay::{
    AttachedContainer, FlagGuard, OverlaySubject, attach_overlay_container, focus_without_scroll,
    is_active_element, measure_overlay_geometry, viewport_size,
};
use crate::page::WebPage;
use controls::{InputElement, InputKind, TextInputControls};
use events::install_listeners;
use lavashell_core::geometry::Rect;
use lavashell_error_chain::message_chain;
use lavashell_platform::Capability;
use lavashell_web_host::{TextareaAttributes, TextareaCommand, TextareaState, place_input_anchor};
use std::cell::Cell;
use std::rc::Rc;
use web_sys::HtmlElement;

mod controls;
mod events;

impl WebExtensions {
    #[must_use]
    pub fn with_text_input(self) -> Self {
        self.with_mirror([Capability::InputMethods], TextInputMirror::start)
    }
}

struct TextInputTarget {
    page: WebPage,
    container: HtmlElement,
    controls: TextInputControls,
    kind: Cell<InputKind>,
    session_active: Cell<bool>,
    refocusing: Cell<bool>,
    anchor_rect: Cell<Option<Rect>>,
}

impl TextInputTarget {
    fn active_input(&self) -> InputElement {
        self.controls.get(self.kind.get())
    }

    fn place_anchor_if_active(&self) {
        if self.session_active.get()
            && let Some(rect) = self.anchor_rect.get()
        {
            self.place_anchor(&self.active_input(), rect);
        }
    }

    fn show_and_focus_active(&self) {
        let active = self.active_input();
        active.show();
        if let Some(rect) = self.anchor_rect.get() {
            self.place_anchor(&active, rect);
        }
        focus_input(&active);
    }

    fn place_anchor(&self, input: &InputElement, caret: Rect) {
        let Some((canvas_box, containing_block)) = measure_overlay_geometry(
            self.page.window(),
            self.page.canvas().element(),
            &self.container,
            OverlaySubject::TextInput,
        ) else {
            return;
        };
        let Some(placed) = place_input_anchor(
            caret,
            canvas_box,
            viewport_size(self.page.document()),
            containing_block,
        ) else {
            log::debug!(
                "cannot place text input anchor: caret or canvas coordinates are not finite"
            );
            return;
        };
        input.apply_anchor(placed);
    }
}

struct TextInputMirror {
    shared: Rc<TextInputTarget>,
    owns_focus: Rc<dyn Fn() -> bool>,
    listeners: Vec<EventListener>,
    attached: Option<AttachedContainer>,
}

impl TextInputMirror {
    fn start(start: DomMirrorStart) -> Result<StartedMirror, WebPlatformError> {
        let document = start.page.document();
        let canvas = start.page.canvas().element();
        let (container, controls) = TextInputControls::create(document)?;
        let (root, attached) =
            attach_overlay_container(canvas, document, &container, OverlayKind::TextInput)?;
        let shared = Rc::new(TextInputTarget {
            page: start.page.clone(),
            container,
            controls,
            kind: Cell::new(InputKind::Plain),
            session_active: Cell::new(false),
            refocusing: Cell::new(false),
            anchor_rect: Cell::new(None),
        });
        let listeners = install_listeners(&start, &shared)?;
        Ok(StartedMirror {
            mirror: Box::new(Self {
                shared,
                owns_focus: start.owns_focus,
                listeners,
                attached: Some(attached),
            }),
            root: Some(root),
        })
    }

    fn apply_value_and_selection(&self, state: &TextareaState) {
        let active = self.shared.active_input();
        let current = match active.read_state() {
            Ok(current) => Some(current),
            Err(error) => {
                log::debug!(
                    "cannot read current text input state before update: {}",
                    message_chain(error)
                );
                None
            }
        };
        if current.as_ref() == Some(state) {
            return;
        }
        if current
            .as_ref()
            .is_none_or(|current| current.value != state.value)
        {
            active.set_value(&state.value);
        }
        if let Err(thrown) = active.set_selection_range_with_direction(
            state.selection_start,
            state.selection_end,
            state.direction.as_str(),
        ) {
            log::debug!(
                "cannot update text input selection: {}",
                JsException::from(thrown)
            );
        }
    }

    fn apply_attributes(&self, attributes: TextareaAttributes) {
        let next_kind = if attributes.concealed {
            InputKind::Concealed
        } else {
            InputKind::Plain
        };
        let previous_kind = self.shared.kind.replace(next_kind);
        let target = self.shared.controls.get(next_kind);
        target.apply_attributes(attributes);
        if next_kind != previous_kind {
            if self.shared.session_active.get() && (self.owns_focus)() {
                self.shared.show_and_focus_active();
            }
            let previous = self.shared.controls.get(previous_kind);
            previous.set_value("");
            previous.reset_anchor();
            previous.hide();
        }
    }

    fn return_focus_if_active(&self) {
        let document = self.shared.page.document();
        for input in self.shared.controls.both() {
            if is_active_element(document, input.as_element()) {
                return_focus_to_canvas(&self.shared.page, &input);
            }
        }
    }
}

impl DomMirror for TextInputMirror {
    fn apply_textarea(&mut self, command: TextareaCommand) {
        match command {
            TextareaCommand::Focus => {
                self.shared.session_active.set(true);
                if !(self.owns_focus)() {
                    return;
                }
                let active = self.shared.active_input();
                if is_active_element(self.shared.page.document(), active.as_element()) {
                    active.show();
                    self.shared.place_anchor_if_active();
                    refocus_active(&self.shared.page, &active, &self.shared.refocusing);
                } else {
                    self.shared.show_and_focus_active();
                }
            }
            TextareaCommand::Blur => {
                self.shared.session_active.set(false);
                self.shared.anchor_rect.set(None);
                self.return_focus_if_active();
                for input in self.shared.controls.both() {
                    input.set_value("");
                    input.reset_anchor();
                    input.hide();
                }
            }
            TextareaCommand::SetValueAndSelection(state) => {
                self.apply_value_and_selection(&state);
            }
            TextareaCommand::MoveAnchorRect(rect) => {
                self.shared.anchor_rect.set(Some(rect));
                self.shared.place_anchor_if_active();
            }
            TextareaCommand::SetInputAttributes(attributes) => {
                self.apply_attributes(attributes);
            }
        }
    }

    fn update_layout(&mut self) {
        self.shared.place_anchor_if_active();
    }
}

impl Drop for TextInputMirror {
    fn drop(&mut self) {
        self.shared.session_active.set(false);
        self.listeners.clear();
        self.return_focus_if_active();
        drop(self.attached.take());
    }
}

fn focus_input(input: &InputElement) {
    if let Err(thrown) = focus_without_scroll(input.as_html_element()) {
        log::debug!("cannot focus text input: {}", JsException::from(thrown));
    }
}

fn refocus_active(page: &WebPage, input: &InputElement, refocusing: &Cell<bool>) {
    let reset = FlagGuard::set(refocusing);
    let html_element = input.as_html_element();
    if let Err(thrown) = html_element.blur() {
        log::debug!(
            "cannot blur text input to refocus: {}",
            JsException::from(thrown)
        );
    }
    if let Err(thrown) = focus_without_scroll(html_element) {
        log::debug!("cannot refocus text input: {}", JsException::from(thrown));
        if !is_active_element(page.document(), input.as_element())
            && let Err(canvas_thrown) = focus_without_scroll(page.canvas().element())
        {
            log::debug!(
                "cannot return focus to canvas after refocus failure: {}",
                JsException::from(canvas_thrown)
            );
        }
    }
    drop(reset);
}

fn return_focus_to_canvas(page: &WebPage, input: &InputElement) {
    let canvas = page.canvas().element();
    if let Err(thrown) = focus_without_scroll(canvas) {
        log::debug!(
            "cannot return focus to canvas: {}",
            JsException::from(thrown)
        );
    }
    if is_active_element(page.document(), input.as_element())
        && let Err(thrown) = input.as_html_element().blur()
    {
        log::debug!("cannot blur text input: {}", JsException::from(thrown));
    }
}
