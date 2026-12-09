// SPDX-License-Identifier: GPL-3.0-only
use super::AriaShared;
use super::focus::{FocusClearReason, FocusTarget};
use crate::error::OverlayKind;
use crate::js_exception::JsException;
use crate::overlay::{
    OverlaySubject, apply_css_rect, clear_css_rect, create_styled_div, measure_overlay_geometry,
    remove_attribute_logged, set_attribute_logged,
};
use lavashell_core::geometry::Rect;
use lavashell_error_chain::message_chain;
use lavashell_web_host::{
    AnchorCanvas, AriaChildPlacement, AriaNodeId, FixedContainingBlock, ValueRange, aria_bool,
    aria_number, place_canvas_rect, plan_child_placement,
};
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;
use web_sys::{Element, EventTarget, HtmlCollection, HtmlElement, Node, Text};

const NODE_STYLES: [(&str, &str); 16] = [
    ("position", "fixed"),
    ("left", "0px"),
    ("top", "0px"),
    ("width", "1px"),
    ("height", "1px"),
    ("margin", "0"),
    ("padding", "0"),
    ("border", "0"),
    ("outline", "none"),
    ("background", "transparent"),
    ("color", "transparent"),
    ("opacity", "0"),
    ("pointer-events", "none"),
    ("overflow", "hidden"),
    ("user-select", "none"),
    ("white-space", "nowrap"),
];

pub(super) struct AriaNode {
    pub(super) element: HtmlElement,
    pub(super) dom_id: String,
    text: Option<Text>,
    bounds: Option<Rect>,
}

#[derive(Default)]
pub(super) struct AriaTree {
    pub(super) nodes: BTreeMap<AriaNodeId, AriaNode>,
    pub(super) focused: Option<FocusTarget>,
    pub(super) labelled_control: Option<Element>,
}

impl AriaShared {
    pub(super) fn create_element(&self, node: AriaNodeId, owns_focus: &dyn Fn() -> bool) {
        if self.tree.borrow().nodes.contains_key(&node) {
            self.remove_element(node, owns_focus);
        }
        let element = match create_styled_div(
            self.page.document(),
            OverlayKind::Accessibility,
            NODE_STYLES,
        ) {
            Ok(element) => element,
            Err(error) => {
                log::debug!("cannot create ARIA mirror node: {}", message_chain(error));
                return;
            }
        };
        let dom_id = self.scope.element_id(node);
        element.set_id(&dom_id);
        element.set_tab_index(-1);
        let replaced = self.tree.borrow_mut().nodes.insert(
            node,
            AriaNode {
                element,
                dom_id,
                text: None,
                bounds: None,
            },
        );
        if let Some(previous) = replaced {
            if owns_focus() {
                self.return_focus_to_canvas_if_inside(
                    previous.element.as_ref(),
                    FocusClearReason::RemovingNode,
                );
            }
            previous.element.remove();
        }
    }

    pub(super) fn remove_element(&self, node: AriaNodeId, owns_focus: &dyn Fn() -> bool) {
        let (removed, cleared_focus) = {
            let mut tree = self.tree.borrow_mut();
            let cleared_focus = tree.focused.is_some_and(|target| target.node == node);
            if cleared_focus {
                tree.focused = None;
            }
            (
                tree.nodes.remove(&node).map(|entry| entry.element),
                cleared_focus,
            )
        };
        if cleared_focus {
            self.clear_text_control_label();
        }
        let Some(element) = removed else {
            return;
        };
        if owns_focus() {
            self.return_focus_to_canvas_if_inside(element.as_ref(), FocusClearReason::RemovingNode);
        }
        element.remove();
    }

    pub(super) fn set_root(&self, node: AriaNodeId, owns_focus: &dyn Fn() -> bool) {
        let Some(element) = self.element(node) else {
            return;
        };
        let container_node: &Node = self.container.as_ref();
        let element_node: &Node = element.as_ref();
        let mut child = container_node.first_child();
        while let Some(current) = child {
            let next = current.next_sibling();
            if &current != element_node {
                if owns_focus() {
                    self.return_focus_to_canvas_if_inside(
                        &current,
                        FocusClearReason::ReplacingRoot,
                    );
                }
                if let Err(thrown) = container_node.remove_child(&current) {
                    log::debug!(
                        "cannot remove previous ARIA root: {}",
                        JsException::from(thrown)
                    );
                }
            }
            child = next;
        }
        if element_node.parent_node().as_ref() != Some(container_node) {
            self.preserve_focus_across_move(element_node, || {
                if let Err(thrown) = container_node.append_child(element_node) {
                    log::debug!("cannot attach ARIA root: {}", JsException::from(thrown));
                }
            });
        }
        self.sync_pending_focus(owns_focus);
    }

    pub(super) fn set_parent_and_order(
        &self,
        node: AriaNodeId,
        parent: AriaNodeId,
        index: usize,
        owns_focus: &dyn Fn() -> bool,
    ) {
        let pair = {
            let tree = self.tree.borrow();
            let Some(child) = tree.nodes.get(&node) else {
                return;
            };
            let Some(parent_entry) = tree.nodes.get(&parent) else {
                return;
            };
            (child.element.clone(), parent_entry.element.clone())
        };
        let (child_element, parent_element) = pair;
        let children = parent_element.children();
        let current_index = find_child_index(&children, child_element.as_ref());
        let AriaChildPlacement::InsertBeforeIndex(before_index) =
            plan_child_placement(current_index, index)
        else {
            return;
        };
        let reference = u32::try_from(before_index)
            .ok()
            .and_then(|position| children.item(position));
        let child_node: &Node = child_element.as_ref();
        let parent_node: &Node = parent_element.as_ref();
        let reference_node = reference.as_deref();
        self.preserve_focus_across_move(child_node, || {
            if let Err(thrown) = parent_node.insert_before(child_node, reference_node) {
                log::debug!(
                    "cannot place ARIA node in parent: {}",
                    JsException::from(thrown)
                );
            }
        });
        if child_node.is_connected() {
            self.sync_pending_focus(owns_focus);
        }
    }

    pub(super) fn set_text(&self, node: AriaNodeId, text: Option<&str>) {
        let mut tree = self.tree.borrow_mut();
        let Some(entry) = tree.nodes.get_mut(&node) else {
            return;
        };
        match (text, &mut entry.text) {
            (Some(value), Some(text_node)) => text_node.set_data(value),
            (Some(value), slot @ None) => {
                let text_node = self.page.document().create_text_node(value);
                let parent_node: &Node = entry.element.as_ref();
                let first_child = parent_node.first_child();
                if let Err(thrown) = parent_node.insert_before(&text_node, first_child.as_ref()) {
                    log::debug!(
                        "cannot insert text into ARIA node: {}",
                        JsException::from(thrown)
                    );
                    return;
                }
                *slot = Some(text_node);
            }
            (None, slot) => {
                if let Some(text_node) = slot.take() {
                    text_node.remove();
                }
            }
        }
    }

    pub(super) fn set_optional_attribute(&self, node: AriaNodeId, name: &str, value: Option<&str>) {
        let Some(element) = self.element(node) else {
            return;
        };
        let element: &Element = element.as_ref();
        match value {
            Some(value) => set_attribute_logged(element, name, value, OverlaySubject::AriaNode),
            None => remove_attribute_logged(element, name, OverlaySubject::AriaNode),
        }
    }

    pub(super) fn set_flag_attribute(&self, node: AriaNodeId, name: &str, held: bool) {
        self.set_optional_attribute(node, name, held.then_some("true"));
    }

    pub(super) fn set_bool_attribute(&self, node: AriaNodeId, name: &str, value: Option<bool>) {
        self.set_optional_attribute(node, name, value.map(aria_bool));
    }

    pub(super) fn set_usize_attribute(&self, node: AriaNodeId, name: &str, value: Option<usize>) {
        let formatted = value.map(|number| number.to_string());
        self.set_optional_attribute(node, name, formatted.as_deref());
    }

    pub(super) fn set_id_list_attribute(
        &self,
        node: AriaNodeId,
        name: &str,
        targets: &[AriaNodeId],
    ) {
        let ids = self.scope.id_list(targets);
        self.set_optional_attribute(node, name, ids.as_deref());
    }

    pub(super) fn set_value_range(&self, node: AriaNodeId, range: Option<ValueRange>) {
        let Some(element) = self.element(node) else {
            return;
        };
        let element: &Element = element.as_ref();
        let range = range.unwrap_or_default();
        set_number_attribute(element, "aria-valuenow", range.now);
        set_number_attribute(element, "aria-valuemin", range.min);
        set_number_attribute(element, "aria-valuemax", range.max);
    }

    pub(super) fn set_bounds(&self, node: AriaNodeId, bounds: Option<Rect>) {
        let element = {
            let mut tree = self.tree.borrow_mut();
            let Some(entry) = tree.nodes.get_mut(&node) else {
                return;
            };
            entry.bounds = bounds;
            entry.element.clone()
        };
        match bounds {
            Some(rect) => {
                let Some((canvas_box, containing_block)) = self.measure_geometry() else {
                    return;
                };
                apply_node_bounds(&element, rect, canvas_box, containing_block);
            }
            None => clear_css_rect(&element.style(), OverlaySubject::AriaNode),
        }
    }

    pub(super) fn reposition_all_bounds(&self) {
        let bounded: Vec<(HtmlElement, Rect)> = {
            let tree = self.tree.borrow();
            tree.nodes
                .values()
                .filter_map(|entry| entry.bounds.map(|rect| (entry.element.clone(), rect)))
                .collect()
        };
        if bounded.is_empty() {
            return;
        }
        let Some((canvas_box, containing_block)) = self.measure_geometry() else {
            return;
        };
        for (element, rect) in bounded {
            apply_node_bounds(&element, rect, canvas_box, containing_block);
        }
    }

    pub(super) fn node_for_event_target(&self, target: Option<EventTarget>) -> Option<AriaNodeId> {
        let target_node = target?.dyn_into::<Node>().ok()?;
        let mut current = match target_node.dyn_into::<Element>() {
            Ok(element) => Some(element),
            Err(node) => node.parent_element(),
        };
        let container_node: &Node = self.container.as_ref();
        let tree = self.tree.borrow();
        while let Some(element) = current {
            let element_node: &Node = element.as_ref();
            if element_node == container_node {
                break;
            }
            let id = element.id();
            if let Some(node_id) = self.scope.parse_element_id(&id)
                && tree.nodes.get(&node_id).is_some_and(|entry| {
                    let stored_node: &Node = entry.element.as_ref();
                    stored_node == element_node
                })
            {
                return Some(node_id);
            }
            current = element.parent_element();
        }
        None
    }

    pub(super) fn clear_tree(&self) {
        self.clear_text_control_label();
        let mut tree = self.tree.borrow_mut();
        tree.nodes.clear();
        tree.focused = None;
    }

    fn element(&self, node: AriaNodeId) -> Option<HtmlElement> {
        self.tree
            .borrow()
            .nodes
            .get(&node)
            .map(|entry| entry.element.clone())
    }

    fn measure_geometry(&self) -> Option<(AnchorCanvas, FixedContainingBlock)> {
        measure_overlay_geometry(
            self.page.window(),
            self.page.canvas().element(),
            &self.container,
            OverlaySubject::AriaNode,
        )
    }
}

fn find_child_index(children: &HtmlCollection, target: &Node) -> Option<usize> {
    let length = children.length();
    for position in 0..length {
        if let Some(item) = children.item(position) {
            let item_node: &Node = item.as_ref();
            if item_node == target {
                return usize::try_from(position).ok();
            }
        }
    }
    None
}

fn set_number_attribute(element: &Element, name: &str, value: Option<f64>) {
    match value.and_then(aria_number) {
        Some(formatted) => {
            set_attribute_logged(element, name, &formatted, OverlaySubject::AriaNode);
        }
        None => remove_attribute_logged(element, name, OverlaySubject::AriaNode),
    }
}

fn apply_node_bounds(
    element: &HtmlElement,
    rect: Rect,
    canvas: AnchorCanvas,
    containing_block: FixedContainingBlock,
) {
    let Some(placed) = place_canvas_rect(rect, canvas, containing_block) else {
        log::debug!("cannot place ARIA bounds: coordinates are not valid");
        return;
    };
    apply_css_rect(&element.style(), placed, OverlaySubject::AriaNode);
}
