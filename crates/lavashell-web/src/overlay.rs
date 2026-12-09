// SPDX-License-Identifier: GPL-3.0-only
use crate::canvas_layout::{computed_style, css_px};
use crate::error::{OverlayKind, OverlayTag, WebPlatformError};
use crate::js_exception::JsException;
use lavashell_error_chain::message_chain;
use lavashell_web_host::{
    AnchorCanvas, CssEdges, CssPoint, CssRect, CssSize, FixedContainingBlock, LinearTransform2d,
};
use std::cell::Cell;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    CssStyleDeclaration, Document, Element, FocusOptions, HtmlCanvasElement, HtmlElement, Node,
    Window,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverlaySubject {
    TextInput,
    AriaNode,
}

pub(crate) struct AttachedContainer(pub(crate) HtmlElement);

impl Drop for AttachedContainer {
    fn drop(&mut self) {
        self.0.remove();
    }
}

pub(crate) struct FlagGuard<'flag> {
    flag: &'flag Cell<bool>,
    previous: bool,
}

impl<'flag> FlagGuard<'flag> {
    pub(crate) fn set(flag: &'flag Cell<bool>) -> Self {
        Self {
            flag,
            previous: flag.replace(true),
        }
    }
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.flag.set(self.previous);
    }
}

pub(crate) fn create_overlay_element<E: JsCast>(
    document: &Document,
    overlay: OverlayKind,
    tag: OverlayTag,
) -> Result<E, WebPlatformError> {
    let element = document.create_element(tag.as_str()).map_err(|thrown| {
        WebPlatformError::CreateOverlayElement {
            overlay,
            cause: JsException::from(thrown),
        }
    })?;
    element
        .dyn_into::<E>()
        .map_err(|other| WebPlatformError::UnexpectedOverlayElement {
            overlay,
            expected: tag,
            actual: other.tag_name().to_ascii_lowercase(),
        })
}

pub(crate) fn apply_overlay_styles<const N: usize>(
    style: &CssStyleDeclaration,
    overlay: OverlayKind,
    properties: [(&str, &str); N],
) -> Result<(), WebPlatformError> {
    for (property, value) in properties {
        style.set_property(property, value).map_err(|thrown| {
            WebPlatformError::ConfigureOverlayElement {
                overlay,
                cause: JsException::from(thrown),
            }
        })?;
    }
    Ok(())
}

pub(crate) fn create_styled_div<const N: usize>(
    document: &Document,
    overlay: OverlayKind,
    styles: [(&str, &str); N],
) -> Result<HtmlElement, WebPlatformError> {
    let element = create_overlay_element::<HtmlElement>(document, overlay, OverlayTag::Div)?;
    apply_overlay_styles(&element.style(), overlay, styles)?;
    Ok(element)
}

pub(crate) fn create_overlay_container(
    document: &Document,
    overlay: OverlayKind,
) -> Result<HtmlElement, WebPlatformError> {
    create_styled_div(document, overlay, CONTAINER_STYLES)
}

pub(crate) fn attach_overlay_container(
    canvas: &HtmlCanvasElement,
    document: &Document,
    container: &HtmlElement,
    overlay: OverlayKind,
) -> Result<(Node, AttachedContainer), WebPlatformError> {
    let host = host_element(canvas, document).ok_or(WebPlatformError::NoOverlayHost(overlay))?;
    let root =
        host.append_child(container)
            .map_err(|thrown| WebPlatformError::AttachOverlayElement {
                overlay,
                cause: JsException::from(thrown),
            })?;
    Ok((root, AttachedContainer(container.clone())))
}

fn host_element(canvas: &HtmlCanvasElement, document: &Document) -> Option<Element> {
    canvas
        .parent_element()
        .or_else(|| document.body().map(Into::into))
        .or_else(|| document.document_element())
}

pub(crate) fn measure_overlay_geometry(
    window: &Window,
    canvas: &HtmlCanvasElement,
    container: &HtmlElement,
    subject: OverlaySubject,
) -> Option<(AnchorCanvas, FixedContainingBlock)> {
    let canvas_box = match measure_anchor_canvas(window, canvas) {
        Ok(Some(canvas_box)) => canvas_box,
        Ok(None) => {
            match subject {
                OverlaySubject::TextInput => log::debug!(
                    "cannot place the text input anchor because the canvas geometry is not usable"
                ),
                OverlaySubject::AriaNode => log::debug!(
                    "cannot place ARIA bounds because the canvas geometry is not usable"
                ),
            }
            return None;
        }
        Err(error) => {
            let chain = message_chain(error);
            match subject {
                OverlaySubject::TextInput => {
                    log::debug!("cannot measure the canvas for the text input anchor: {chain}");
                }
                OverlaySubject::AriaNode => {
                    log::debug!("cannot measure the canvas for ARIA bounds: {chain}");
                }
            }
            return None;
        }
    };
    let containing_block = match measure_containing_block(window, container) {
        Ok(Some(containing_block)) => containing_block,
        Ok(None) => {
            match subject {
                OverlaySubject::TextInput => log::debug!(
                    "cannot place the text input anchor because its fixed containing block is not usable"
                ),
                OverlaySubject::AriaNode => log::debug!(
                    "cannot place ARIA bounds because the fixed containing block is not usable"
                ),
            }
            return None;
        }
        Err(error) => {
            let chain = message_chain(error);
            match subject {
                OverlaySubject::TextInput => {
                    log::debug!("cannot measure the container for the text input anchor: {chain}");
                }
                OverlaySubject::AriaNode => {
                    log::debug!("cannot measure the container for ARIA bounds: {chain}");
                }
            }
            return None;
        }
    };
    Some((canvas_box, containing_block))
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

pub(crate) fn viewport_size(document: &Document) -> Option<CssSize> {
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

pub(crate) fn is_active_element(document: &Document, element: &Element) -> bool {
    let Some(active) = document.active_element() else {
        return false;
    };
    let active_node: &Node = active.as_ref();
    let target_node: &Node = element.as_ref();
    active_node == target_node
}

pub(crate) fn active_element_inside(document: &Document, ancestor: &Node) -> Option<HtmlElement> {
    let active = document.active_element()?;
    let active_node: &Node = active.as_ref();
    if ancestor.contains(Some(active_node)) {
        active.dyn_into::<HtmlElement>().ok()
    } else {
        None
    }
}

pub(crate) fn focus_without_scroll(element: &HtmlElement) -> Result<(), JsValue> {
    let options = FocusOptions::new();
    options.set_prevent_scroll(true);
    element.focus_with_options(&options)
}

pub(crate) fn set_attribute_logged(
    element: &Element,
    name: &str,
    value: &str,
    subject: OverlaySubject,
) {
    if let Err(thrown) = element.set_attribute(name, value) {
        let cause = JsException::from(thrown);
        match subject {
            OverlaySubject::TextInput => {
                log::debug!("cannot set attribute {name} on the text input element: {cause}");
            }
            OverlaySubject::AriaNode => {
                log::debug!("cannot set attribute {name} on the ARIA mirror node: {cause}");
            }
        }
    }
}

pub(crate) fn remove_attribute_logged(element: &Element, name: &str, subject: OverlaySubject) {
    if let Err(thrown) = element.remove_attribute(name) {
        let cause = JsException::from(thrown);
        match subject {
            OverlaySubject::TextInput => {
                log::debug!("cannot remove attribute {name} from the text input element: {cause}");
            }
            OverlaySubject::AriaNode => {
                log::debug!("cannot remove attribute {name} from the ARIA mirror node: {cause}");
            }
        }
    }
}

pub(crate) fn set_style_logged(
    style: &CssStyleDeclaration,
    property: &str,
    value: &str,
    subject: OverlaySubject,
) {
    if let Err(thrown) = style.set_property(property, value) {
        let cause = JsException::from(thrown);
        match subject {
            OverlaySubject::TextInput => {
                log::debug!(
                    "cannot set CSS property {property} on the text input element: {cause}"
                );
            }
            OverlaySubject::AriaNode => {
                log::debug!("cannot set CSS property {property} on the ARIA mirror node: {cause}");
            }
        }
    }
}

pub(crate) fn remove_style_logged(
    style: &CssStyleDeclaration,
    property: &str,
    subject: OverlaySubject,
) {
    if let Err(thrown) = style.remove_property(property) {
        let cause = JsException::from(thrown);
        match subject {
            OverlaySubject::TextInput => {
                log::debug!(
                    "cannot remove CSS property {property} from the text input element: {cause}"
                );
            }
            OverlaySubject::AriaNode => {
                log::debug!(
                    "cannot remove CSS property {property} from the ARIA mirror node: {cause}"
                );
            }
        }
    }
}

pub(crate) fn apply_css_rect(style: &CssStyleDeclaration, rect: CssRect, subject: OverlaySubject) {
    set_style_logged(style, "left", &format!("{}px", rect.x()), subject);
    set_style_logged(style, "top", &format!("{}px", rect.y()), subject);
    set_style_logged(style, "width", &format!("{}px", rect.width()), subject);
    set_style_logged(style, "height", &format!("{}px", rect.height()), subject);
}

pub(crate) fn clear_css_rect(style: &CssStyleDeclaration, subject: OverlaySubject) {
    set_style_logged(style, "left", "0px", subject);
    set_style_logged(style, "top", "0px", subject);
    set_style_logged(style, "width", "1px", subject);
    set_style_logged(style, "height", "1px", subject);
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
