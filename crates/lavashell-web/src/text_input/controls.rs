// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{TextInputTag, WebPlatformError};
use crate::js_exception::JsException;
use lavashell_web_host::{
    CssRect, SelectionDirection, TextareaAttributes, TextareaState, UnknownSelectionDirection,
};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    CssStyleDeclaration, Document, Element, EventTarget, HtmlElement, HtmlInputElement,
    HtmlTextAreaElement, Node,
};

const CONTAINER_STYLES: [(&str, &str); 10] = [
    ("position", "fixed"),
    ("left", "0"),
    ("top", "0"),
    ("width", "0"),
    ("height", "0"),
    ("overflow", "hidden"),
    ("margin", "0"),
    ("padding", "0"),
    ("border", "0"),
    ("pointer-events", "none"),
];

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
        remove_style_logged(&html_element.style(), "display");
    }

    pub(super) fn hide(&self) {
        let html_element = self.as_html_element();
        html_element.set_hidden(true);
        set_style_logged(&html_element.style(), "display", "none");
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
            );
        }
        set_attribute_logged(element, "inputmode", attributes.input_mode);
        match attributes.enter_key_hint {
            Some(hint) => set_attribute_logged(element, "enterkeyhint", hint),
            None => remove_attribute_logged(element, "enterkeyhint"),
        }
        set_attribute_logged(element, "autocapitalize", attributes.autocapitalize);
        html_element.set_spellcheck(attributes.spellcheck);
        match attributes.autocorrect() {
            Some(value) => set_attribute_logged(element, "autocorrect", value),
            None => remove_attribute_logged(element, "autocorrect"),
        }
    }

    pub(super) fn apply_anchor(&self, placed: CssRect) {
        let style = self.as_html_element().style();
        set_style_logged(&style, "left", &format!("{}px", placed.x()));
        set_style_logged(&style, "top", &format!("{}px", placed.y()));
        set_style_logged(&style, "width", &format!("{}px", placed.width()));
        set_style_logged(&style, "height", &format!("{}px", placed.height()));
    }

    pub(super) fn reset_anchor(&self) {
        let style = self.as_html_element().style();
        set_style_logged(&style, "left", "0px");
        set_style_logged(&style, "top", "0px");
        set_style_logged(&style, "width", "1px");
        set_style_logged(&style, "height", "1px");
    }
}

#[derive(Clone)]
pub(super) struct TextInputControls {
    plain: HtmlTextAreaElement,
    concealed: HtmlInputElement,
}

impl TextInputControls {
    pub(super) fn create(document: &Document) -> Result<(HtmlElement, Self), WebPlatformError> {
        let container = create_element::<HtmlElement>(document, TextInputTag::Div)?;
        apply_styles(&container.style(), CONTAINER_STYLES)?;

        let plain = create_element::<HtmlTextAreaElement>(document, TextInputTag::Textarea)?;
        plain.set_tab_index(-1);
        plain.set_autocomplete("off");
        plain.set_wrap("soft");
        plain.set_hidden(true);
        apply_styles(&plain.style(), INITIAL_STYLES)?;

        let concealed = create_element::<HtmlInputElement>(document, TextInputTag::Input)?;
        concealed.set_type("password");
        concealed.set_tab_index(-1);
        concealed.set_autocomplete("off");
        concealed.set_hidden(true);
        apply_styles(&concealed.style(), INITIAL_STYLES)?;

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

fn create_element<E: JsCast>(
    document: &Document,
    tag: TextInputTag,
) -> Result<E, WebPlatformError> {
    let element = document
        .create_element(tag.as_str())
        .map_err(|thrown| WebPlatformError::CreateTextInput(JsException::from(thrown)))?;
    element
        .dyn_into::<E>()
        .map_err(|other| WebPlatformError::UnexpectedTextInputElement {
            expected: tag,
            actual: other.tag_name().to_ascii_lowercase(),
        })
}

fn apply_styles<const N: usize>(
    style: &CssStyleDeclaration,
    properties: [(&str, &str); N],
) -> Result<(), WebPlatformError> {
    for (property, value) in properties {
        style
            .set_property(property, value)
            .map_err(|thrown| WebPlatformError::ConfigureTextInput(JsException::from(thrown)))?;
    }
    Ok(())
}

fn append_child(parent: &Node, child: &Node) -> Result<(), WebPlatformError> {
    parent
        .append_child(child)
        .map(drop)
        .map_err(|thrown| WebPlatformError::AttachTextInput(JsException::from(thrown)))
}

fn set_attribute_logged(element: &Element, name: &str, value: &str) {
    if let Err(thrown) = element.set_attribute(name, value) {
        log::debug!(
            "cannot set {name} on text input: {}",
            JsException::from(thrown)
        );
    }
}

fn remove_attribute_logged(element: &Element, name: &str) {
    if let Err(thrown) = element.remove_attribute(name) {
        log::debug!(
            "cannot remove {name} from text input: {}",
            JsException::from(thrown)
        );
    }
}

fn set_style_logged(style: &CssStyleDeclaration, property: &str, value: &str) {
    if let Err(thrown) = style.set_property(property, value) {
        log::debug!(
            "cannot set {property} on text input: {}",
            JsException::from(thrown)
        );
    }
}

fn remove_style_logged(style: &CssStyleDeclaration, property: &str) {
    if let Err(thrown) = style.remove_property(property) {
        log::debug!(
            "cannot remove {property} from text input: {}",
            JsException::from(thrown)
        );
    }
}
