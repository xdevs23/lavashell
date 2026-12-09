// SPDX-License-Identifier: GPL-3.0-only
use crate::canvas_layout::{computed_style, css_px};
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use crate::listeners::EventListener;
use crate::mirrors::{DomMirror, DomMirrorStart, StartedMirror, WebExtensions};
use crate::page::WebPage;
use controls::{InputElement, InputKind, TextInputControls};
use events::install_listeners;
use lavashell_core::geometry::Rect;
use lavashell_error_chain::message_chain;
use lavashell_platform::Capability;
use lavashell_web_host::{
    AnchorCanvas, CssEdges, CssPoint, CssRect, CssSize, FixedContainingBlock, LinearTransform2d,
    TextareaAttributes, TextareaCommand, TextareaState, place_input_anchor,
};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsValue;
use web_sys::{
    CssStyleDeclaration, Document, Element, FocusOptions, HtmlCanvasElement, HtmlElement, Node,
    Window,
};

mod controls;
mod events;

impl WebExtensions {
    #[must_use]
    pub fn with_text_input(self) -> Self {
        self.with_mirror([Capability::InputMethods], TextInputMirror::start)
    }
}

struct AttachedContainer(HtmlElement);

impl Drop for AttachedContainer {
    fn drop(&mut self) {
        self.0.remove();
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
        let window = self.page.window();
        let canvas = self.page.canvas().element();
        let canvas_box = match measure_anchor_canvas(window, canvas) {
            Ok(Some(canvas_box)) => canvas_box,
            Ok(None) => {
                log::debug!("cannot place text input anchor: canvas geometry is not usable");
                return;
            }
            Err(error) => {
                log::debug!(
                    "cannot measure canvas for text input anchor: {}",
                    message_chain(error)
                );
                return;
            }
        };
        let containing_block = match measure_containing_block(window, &self.container) {
            Ok(Some(containing_block)) => containing_block,
            Ok(None) => {
                log::debug!("cannot place text input anchor: fixed containing block is not usable");
                return;
            }
            Err(error) => {
                log::debug!(
                    "cannot measure text input container: {}",
                    message_chain(error)
                );
                return;
            }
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

struct RefocusGuard<'flag> {
    flag: &'flag Cell<bool>,
    previous: bool,
}

impl Drop for RefocusGuard<'_> {
    fn drop(&mut self) {
        self.flag.set(self.previous);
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
        let host = text_input_host(canvas, document)?;
        let root = host
            .append_child(&container)
            .map_err(|thrown| WebPlatformError::AttachTextInput(JsException::from(thrown)))?;
        let attached = AttachedContainer(container.clone());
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

fn text_input_host(
    canvas: &HtmlCanvasElement,
    document: &Document,
) -> Result<Element, WebPlatformError> {
    canvas
        .parent_element()
        .or_else(|| document.body().map(Into::into))
        .or_else(|| document.document_element())
        .ok_or(WebPlatformError::NoTextInputHost)
}

fn measure_anchor_canvas(
    window: &Window,
    canvas: &HtmlCanvasElement,
) -> Result<Option<AnchorCanvas>, WebPlatformError> {
    let element: &Element = canvas.as_ref();
    let style = computed_style(window, element)?;
    let rect = canvas.get_bounding_client_rect();
    let Some(bounding_rect) = CssRect::new(rect.left(), rect.top(), rect.width(), rect.height())
    else {
        return Ok(None);
    };
    let Some(chrome) = read_chrome(&style) else {
        return Ok(None);
    };
    let Some(border_box) = read_border_box(canvas, &style, chrome) else {
        return Ok(None);
    };
    let Some(transform) = cumulative_linear_transform(window, element)? else {
        return Ok(None);
    };
    Ok(AnchorCanvas::new(
        bounding_rect,
        border_box,
        chrome,
        transform,
    ))
}

fn measure_containing_block(
    window: &Window,
    container: &HtmlElement,
) -> Result<Option<FixedContainingBlock>, WebPlatformError> {
    let rect = container.get_bounding_client_rect();
    let Some(origin) = CssPoint::new(rect.left(), rect.top()) else {
        return Ok(None);
    };
    let transform = match container.parent_element() {
        Some(parent) => {
            let Some(transform) = cumulative_linear_transform(window, &parent)? else {
                return Ok(None);
            };
            transform
        }
        None => LinearTransform2d::IDENTITY,
    };
    Ok(FixedContainingBlock::new(origin, transform))
}

fn read_chrome(style: &CssStyleDeclaration) -> Option<CssEdges> {
    CssEdges::new(
        css_px(style, "border-left-width").unwrap_or(0.0)
            + css_px(style, "padding-left").unwrap_or(0.0),
        css_px(style, "border-right-width").unwrap_or(0.0)
            + css_px(style, "padding-right").unwrap_or(0.0),
        css_px(style, "border-top-width").unwrap_or(0.0)
            + css_px(style, "padding-top").unwrap_or(0.0),
        css_px(style, "border-bottom-width").unwrap_or(0.0)
            + css_px(style, "padding-bottom").unwrap_or(0.0),
    )
}

fn read_border_box(
    canvas: &HtmlCanvasElement,
    style: &CssStyleDeclaration,
    chrome: CssEdges,
) -> Option<CssSize> {
    if let (Some(width), Some(height)) = (css_px(style, "width"), css_px(style, "height")) {
        let is_border_box = style
            .get_property_value("box-sizing")
            .is_ok_and(|value| value == "border-box");
        return if is_border_box {
            CssSize::new(width, height)
        } else {
            CssSize::new(
                width + chrome.left() + chrome.right(),
                height + chrome.top() + chrome.bottom(),
            )
        };
    }
    CssSize::new(
        f64::from(canvas.offset_width()),
        f64::from(canvas.offset_height()),
    )
}

fn cumulative_linear_transform(
    window: &Window,
    start: &Element,
) -> Result<Option<LinearTransform2d>, WebPlatformError> {
    let mut total = LinearTransform2d::IDENTITY;
    let mut current = Some(start.clone());
    while let Some(element) = current {
        let style = computed_style(window, &element)?;
        let Some(local) = element_linear_transform(&style) else {
            return Ok(None);
        };
        let Some(composed) = local.compose(total) else {
            return Ok(None);
        };
        total = composed;
        current = element.parent_element();
    }
    Ok(Some(total))
}

fn element_linear_transform(style: &CssStyleDeclaration) -> Option<LinearTransform2d> {
    let rotate = style
        .get_property_value("rotate")
        .ok()
        .map_or(Some(LinearTransform2d::IDENTITY), |value| {
            LinearTransform2d::parse_css_rotate(&value)
        })?;
    let scale = style
        .get_property_value("scale")
        .ok()
        .map_or(Some(LinearTransform2d::IDENTITY), |value| {
            LinearTransform2d::parse_css_scale(&value)
        })?;
    let transform = style
        .get_property_value("transform")
        .ok()
        .map_or(Some(LinearTransform2d::IDENTITY), |value| {
            LinearTransform2d::parse_css_transform(&value)
        })?;
    rotate.compose(scale)?.compose(transform)
}

fn viewport_size(document: &Document) -> Option<CssSize> {
    let Some(root) = document.document_element() else {
        log::debug!("cannot read viewport size: document has no root element");
        return None;
    };
    let width = f64::from(root.client_width());
    let height = f64::from(root.client_height());
    (width > 0.0 && height > 0.0)
        .then(|| CssSize::new(width, height))
        .flatten()
}

fn is_active_element(document: &Document, element: &Element) -> bool {
    let Some(active) = document.active_element() else {
        return false;
    };
    let active_node: &Node = active.as_ref();
    let target_node: &Node = element.as_ref();
    active_node == target_node
}

fn focus_without_scroll(element: &HtmlElement) -> Result<(), JsValue> {
    let options = FocusOptions::new();
    options.set_prevent_scroll(true);
    element.focus_with_options(&options)
}

fn focus_input(input: &InputElement) {
    if let Err(thrown) = focus_without_scroll(input.as_html_element()) {
        log::debug!("cannot focus text input: {}", JsException::from(thrown));
    }
}

fn refocus_active(page: &WebPage, input: &InputElement, refocusing: &Cell<bool>) {
    let reset = RefocusGuard {
        flag: refocusing,
        previous: refocusing.replace(true),
    };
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
