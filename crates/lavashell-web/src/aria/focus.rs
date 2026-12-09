// SPDX-License-Identifier: GPL-3.0-only
use super::AriaShared;
use crate::js_exception::JsException;
use crate::overlay::{
    FlagGuard, OverlaySubject, active_element_inside, focus_without_scroll, is_active_element,
    remove_attribute_logged, set_attribute_logged,
};
use lavashell_web_host::AriaNodeId;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement, HtmlInputElement, HtmlTextAreaElement, Node};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FocusClearReason {
    RemovingNode,
    ReplacingRoot,
    ClearingFocus,
    DetachingMirror,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FocusTarget {
    pub(super) node: AriaNodeId,
    pub(super) applied: bool,
}

struct ResolvedFocus {
    node: AriaNodeId,
    element: HtmlElement,
    dom_id: String,
}

impl AriaShared {
    pub(super) fn set_focus(&self, target: Option<AriaNodeId>, owns_focus: &dyn Fn() -> bool) {
        self.tree.borrow_mut().focused = target.map(|node| FocusTarget {
            node,
            applied: false,
        });
        if target.is_some() {
            self.sync_focus_state(owns_focus, false);
            return;
        }
        self.clear_text_control_label();
        if owns_focus() && focused_text_control(self.page.document()).is_none() {
            self.return_focus_to_canvas_if_inside(
                self.container.as_ref(),
                FocusClearReason::ClearingFocus,
            );
        }
    }

    pub(super) fn sync_pending_focus(&self, owns_focus: &dyn Fn() -> bool) {
        self.sync_focus_state(owns_focus, true);
    }

    pub(super) fn sync_focus_on_canvas_focus(&self, owns_focus: &dyn Fn() -> bool) {
        self.sync_focus_state(owns_focus, false);
    }

    pub(super) fn sync_text_control_label(&self, owns_focus: &dyn Fn() -> bool) {
        if !owns_focus() {
            self.clear_text_control_label();
            return;
        }
        let Some(control) = focused_text_control(self.page.document()) else {
            self.clear_text_control_label();
            return;
        };
        let focused = {
            let tree = self.tree.borrow();
            tree.focused.and_then(|target| {
                tree.nodes
                    .get(&target.node)
                    .map(|entry| (entry.element.clone(), entry.dom_id.clone()))
            })
        };
        match focused {
            Some((element, dom_id)) if element.is_connected() => {
                self.set_text_control_label(&control, &dom_id);
            }
            Some(_) | None => self.clear_text_control_label(),
        }
    }

    pub(super) fn return_focus_to_canvas_if_inside(
        &self,
        ancestor: &Node,
        reason: FocusClearReason,
    ) {
        if active_element_inside(self.page.document(), ancestor).is_none() {
            return;
        }
        let guard = FlagGuard::set(&self.syncing_focus);
        if let Err(thrown) = focus_without_scroll(self.page.canvas().element()) {
            let cause = JsException::from(thrown);
            match reason {
                FocusClearReason::RemovingNode => log::debug!(
                    "cannot return focus to the canvas while removing an ARIA node: {cause}"
                ),
                FocusClearReason::ReplacingRoot => log::debug!(
                    "cannot return focus to the canvas while replacing the ARIA root: {cause}"
                ),
                FocusClearReason::ClearingFocus => log::debug!(
                    "cannot return focus to the canvas while clearing ARIA focus: {cause}"
                ),
                FocusClearReason::DetachingMirror => log::debug!(
                    "cannot return focus to the canvas while detaching the ARIA mirror: {cause}"
                ),
            }
        }
        drop(guard);
    }

    pub(super) fn preserve_focus_across_move(&self, moving: &Node, move_node: impl FnOnce()) {
        let document = self.page.document();
        let active = active_element_inside(document, moving);
        let guard = active
            .is_some()
            .then(|| FlagGuard::set(&self.syncing_focus));
        move_node();
        if let Some(focused) = active
            && !is_active_element(document, focused.as_ref())
            && let Err(thrown) = focus_without_scroll(&focused)
        {
            log::debug!(
                "cannot restore ARIA focus after moving node: {}",
                JsException::from(thrown)
            );
        }
        drop(guard);
    }

    pub(super) fn clear_text_control_label(&self) {
        let previous = self.tree.borrow_mut().labelled_control.take();
        if let Some(control) = previous {
            remove_attribute_logged(&control, "aria-labelledby", OverlaySubject::TextInput);
        }
    }

    fn sync_focus_state(&self, owns_focus: &dyn Fn() -> bool, only_pending: bool) {
        let target = {
            let tree = self.tree.borrow();
            tree.focused
                .filter(|target| !only_pending || !target.applied)
                .and_then(|target| {
                    tree.nodes.get(&target.node).map(|entry| ResolvedFocus {
                        node: target.node,
                        element: entry.element.clone(),
                        dom_id: entry.dom_id.clone(),
                    })
                })
        };
        if !owns_focus() {
            self.clear_text_control_label();
            return;
        }
        let document = self.page.document();
        if let Some(control) = focused_text_control(document) {
            match target {
                Some(resolved) if resolved.element.is_connected() => {
                    self.set_text_control_label(&control, &resolved.dom_id);
                }
                Some(_) => self.clear_text_control_label(),
                None if !only_pending => self.clear_text_control_label(),
                None => {}
            }
            return;
        }
        self.clear_text_control_label();
        let Some(target) = target else {
            return;
        };
        if !target.element.is_connected() {
            return;
        }
        if !is_active_element(document, target.element.as_ref()) {
            let guard = FlagGuard::set(&self.syncing_focus);
            if let Err(thrown) = focus_without_scroll(&target.element) {
                log::debug!("cannot focus ARIA node: {}", JsException::from(thrown));
                drop(guard);
                return;
            }
            drop(guard);
        }
        if is_active_element(document, target.element.as_ref()) {
            let mut tree = self.tree.borrow_mut();
            if tree
                .focused
                .is_some_and(|current| current.node == target.node)
            {
                tree.focused = Some(FocusTarget {
                    node: target.node,
                    applied: true,
                });
            }
        }
    }

    fn set_text_control_label(&self, control: &Element, dom_id: &str) {
        let previous = {
            let mut tree = self.tree.borrow_mut();
            let same = tree.labelled_control.as_ref().is_some_and(|existing| {
                let existing_node: &Node = existing.as_ref();
                let control_node: &Node = control.as_ref();
                existing_node == control_node
            });
            if same {
                None
            } else {
                tree.labelled_control.replace(control.clone())
            }
        };
        if let Some(previous) = previous {
            remove_attribute_logged(&previous, "aria-labelledby", OverlaySubject::TextInput);
        }
        if control.get_attribute("aria-labelledby").as_deref() != Some(dom_id) {
            set_attribute_logged(
                control,
                "aria-labelledby",
                dom_id,
                OverlaySubject::TextInput,
            );
        }
    }
}

fn focused_text_control(document: &Document) -> Option<Element> {
    document.active_element().filter(|active| {
        active.is_instance_of::<HtmlTextAreaElement>()
            || active.is_instance_of::<HtmlInputElement>()
    })
}
