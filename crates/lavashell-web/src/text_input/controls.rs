// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{OverlayKind, OverlayTag, WebPlatformError};
use crate::js_exception::JsException;
use crate::overlay::{
    OverlaySubject, apply_css_rect, apply_overlay_styles, clear_css_rect, create_overlay_container,
    create_overlay_element, remove_attribute_logged, remove_style_logged, set_attribute_logged,
    set_style_logged,
};
use lavashell_web_host::{
    CssRect, SelectionDirection, TextareaAttributes, TextareaState, UnknownSelectionDirection,
};
use wasm_bindgen::JsValue;
use web_sys::{
    Document, Element, EventTarget, HtmlElement, HtmlInputElement, HtmlTextAreaElement, Node,
};

const INITIAL_STYLES: [(&str, &str); 18] = [
    ("position", "fixed"),
    ("top", "0px"),
    ("left", "0px"),
    ("width", "1px"),
    ("height", "1px"),
    ("margin", "0"),
    ("padding", "0"),
    ("border", "0"),
    ("outline", "none"),
    ("background", "transparent"),
    ("color", "transparent"),
    ("caret-color", "transparent"),
    ("opacity", "0"),
    ("pointer-events", "none"),
    ("resize", "none"),
    ("overflow", "hidden"),
    ("white-space", "pre"),
    ("display", "none"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InputKind {
    Plain,
    Concealed,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum SelectionReadError {
    #[error("cannot read text input selectionStart")]
    ReadStart(#[source] JsException),
    #[error("text input reported no selectionStart")]
    MissingStart,
    #[error("cannot read text input selectionEnd")]
    ReadEnd(#[source] JsException),
    #[error("text input reported no selectionEnd")]
    MissingEnd,
    #[error("cannot read text input selectionDirection")]
    ReadDirection(#[source] JsException),
    #[error("text input reported no selectionDirection")]
    MissingDirection,
    #[error("text input reported an unknown selectionDirection")]
    UnknownDirection(#[from] UnknownSelectionDirection),
}

#[derive(Clone)]
pub(super) enum InputElement {
    Plain(HtmlTextAreaElement),
    Concealed(HtmlInputElement),
}

impl InputElement {
    pub(super) const fn kind(&self) -> InputKind {
        match self {
            Self::Plain(_) => InputKind::Plain,
            Self::Concealed(_) => InputKind::Concealed,
        }
    }

    pub(super) fn as_html_element(&self) -> &HtmlElement {
        match self {
            Self::Plain(textarea) => textarea.as_ref(),
            Self::Concealed(input) => input.as_ref(),
        }
    }

    pub(super) fn as_element(&self) -> &Element {
        match self {
            Self::Plain(textarea) => textarea.as_ref(),
            Self::Concealed(input) => input.as_ref(),
        }
    }

    pub(super) fn as_event_target(&self) -> &EventTarget {
        match self {
            Self::Plain(textarea) => textarea.as_ref(),
            Self::Concealed(input) => input.as_ref(),
        }
    }

    pub(super) fn show(&self) {
        let html_element = self.as_html_element();
        html_element.set_hidden(false);
        remove_style_logged(&html_element.style(), "display", OverlaySubject::TextInput);
    }

    pub(super) fn hide(&self) {
        let html_element = self.as_html_element();
        html_element.set_hidden(true);
        set_style_logged(
            &html_element.style(),
            "display",
            "none",
            OverlaySubject::TextInput,
        );
    }

    pub(super) fn set_value(&self, value: &str) {
        match self {
            Self::Plain(textarea) => textarea.set_value(value),
            Self::Concealed(input) => input.set_value(value),
        }
    }

    pub(super) fn set_selection_range_with_direction(
        &self,
        start: u32,
        end: u32,
        direction: &str,
    ) -> Result<(), JsValue> {
        match self {
            Self::Plain(textarea) => {
                textarea.set_selection_range_with_direction(start, end, direction)
            }
            Self::Concealed(input) => {
                input.set_selection_range_with_direction(start, end, direction)
            }
        }
    }

    pub(super) fn read_state(&self) -> Result<TextareaState, SelectionReadError> {
        let (value, start, end, direction) = match self {
            Self::Plain(textarea) => (
                textarea.value(),
                textarea.selection_start(),
                textarea.selection_end(),
                textarea.selection_direction(),
            ),
            Self::Concealed(input) => (
                input.value(),
                input.selection_start(),
                input.selection_end(),
                input.selection_direction(),
            ),
        };
        let selection_start = start
            .map_err(|thrown| SelectionReadError::ReadStart(JsException::from(thrown)))?
            .ok_or(SelectionReadError::MissingStart)?;
        let selection_end = end
            .map_err(|thrown| SelectionReadError::ReadEnd(JsException::from(thrown)))?
            .ok_or(SelectionReadError::MissingEnd)?;
        let direction_name = direction
            .map_err(|thrown| SelectionReadError::ReadDirection(JsException::from(thrown)))?
            .ok_or(SelectionReadError::MissingDirection)?;
        let direction = direction_name.parse::<SelectionDirection>()?;
        Ok(TextareaState {
            value,
            selection_start,
            selection_end,
            direction,
        })
    }

    pub(super) fn apply_attributes(&self, attributes: TextareaAttributes) {
        let element = self.as_element();
        let html_element = self.as_html_element();
        if let Self::Plain(textarea) = self {
            set_attribute_logged(
                element,
                "aria-multiline",
                if attributes.multiline {
                    "true"
                } else {
                    "false"
                },
                OverlaySubject::TextInput,
            );
            let style = textarea.style();
            set_style_logged(
                &style,
                "white-space",
                if attributes.multiline {
                    "pre-wrap"
                } else {
                    "pre"
                },
                OverlaySubject::TextInput,
            );
        }
        set_attribute_logged(
            element,
            "inputmode",
            attributes.input_mode,
            OverlaySubject::TextInput,
        );
        match attributes.enter_key_hint {
            Some(hint) => {
                set_attribute_logged(element, "enterkeyhint", hint, OverlaySubject::TextInput);
            }
            None => remove_attribute_logged(element, "enterkeyhint", OverlaySubject::TextInput),
        }
        set_attribute_logged(
            element,
            "autocapitalize",
            attributes.autocapitalize,
            OverlaySubject::TextInput,
        );
        html_element.set_spellcheck(attributes.spellcheck);
        match attributes.autocorrect() {
            Some(value) => {
                set_attribute_logged(element, "autocorrect", value, OverlaySubject::TextInput);
            }
            None => remove_attribute_logged(element, "autocorrect", OverlaySubject::TextInput),
        }
    }

    pub(super) fn apply_anchor(&self, placed: CssRect) {
        apply_css_rect(
            &self.as_html_element().style(),
            placed,
            OverlaySubject::TextInput,
        );
    }

    pub(super) fn reset_anchor(&self) {
        clear_css_rect(&self.as_html_element().style(), OverlaySubject::TextInput);
    }
}

#[derive(Clone)]
pub(super) struct TextInputControls {
    plain: HtmlTextAreaElement,
    concealed: HtmlInputElement,
}

impl TextInputControls {
    pub(super) fn create(document: &Document) -> Result<(HtmlElement, Self), WebPlatformError> {
        let container = create_overlay_container(document, OverlayKind::TextInput)?;

        let plain = create_overlay_element::<HtmlTextAreaElement>(
            document,
            OverlayKind::TextInput,
            OverlayTag::Textarea,
        )?;
        plain.set_tab_index(-1);
        plain.set_autocomplete("off");
        plain.set_wrap("soft");
        plain.set_hidden(true);
        apply_overlay_styles(&plain.style(), OverlayKind::TextInput, INITIAL_STYLES)?;

        let concealed = create_overlay_element::<HtmlInputElement>(
            document,
            OverlayKind::TextInput,
            OverlayTag::Input,
        )?;
        concealed.set_type("password");
        concealed.set_tab_index(-1);
        concealed.set_autocomplete("off");
        concealed.set_hidden(true);
        apply_overlay_styles(&concealed.style(), OverlayKind::TextInput, INITIAL_STYLES)?;

        append_child(&container, &plain)?;
        append_child(&container, &concealed)?;
        Ok((container, Self { plain, concealed }))
    }

    pub(super) fn get(&self, kind: InputKind) -> InputElement {
        match kind {
            InputKind::Plain => InputElement::Plain(self.plain.clone()),
            InputKind::Concealed => InputElement::Concealed(self.concealed.clone()),
        }
    }

    pub(super) fn both(&self) -> [InputElement; 2] {
        [
            InputElement::Plain(self.plain.clone()),
            InputElement::Concealed(self.concealed.clone()),
        ]
    }
}

fn append_child(parent: &Node, child: &Node) -> Result<(), WebPlatformError> {
    parent
        .append_child(child)
        .map(drop)
        .map_err(|thrown| WebPlatformError::AttachOverlayElement {
            overlay: OverlayKind::TextInput,
            cause: JsException::from(thrown),
        })
}
