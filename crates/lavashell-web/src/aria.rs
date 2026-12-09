// SPDX-License-Identifier: GPL-3.0-only
use crate::animation_frames::AnimationFrames;
use crate::error::{OverlayKind, WebPlatformError};
use crate::listeners::EventListener;
use crate::mirrors::{DomMirror, DomMirrorStart, StartedMirror, WebExtensions};
use crate::overlay::{AttachedContainer, attach_overlay_container, create_overlay_container};
use crate::page::WebPage;
use dom::AriaTree;
use events::install_listeners;
use focus::FocusClearReason;
use lavashell_platform::Capability;
use lavashell_web_host::{AriaIdScope, AriaMutation};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_sys::{Document, HtmlElement};

mod dom;
mod events;
mod focus;

thread_local! {
    static NEXT_ARIA_MIRROR: Cell<u64> = const { Cell::new(0) };
}

impl WebExtensions {
    #[must_use]
    pub fn with_accessibility(self) -> Self {
        self.with_mirror([Capability::Accessibility], AriaDomMirror::start)
    }
}

pub(super) struct AriaShared {
    page: WebPage,
    container: HtmlElement,
    scope: AriaIdScope,
    tree: RefCell<AriaTree>,
    syncing_focus: Cell<bool>,
}

struct AriaDomMirror {
    shared: Rc<AriaShared>,
    owns_focus: Rc<dyn Fn() -> bool>,
    on_accessibility_active: Rc<dyn Fn(bool)>,
    listeners: Vec<EventListener>,
    reposition_frame: Option<Rc<AnimationFrames>>,
    attached: Option<AttachedContainer>,
}

impl AriaDomMirror {
    fn start(start: DomMirrorStart) -> Result<StartedMirror, WebPlatformError> {
        let document = start.page.document();
        let canvas = start.page.canvas().element();
        let scope = claim_aria_scope(document);
        let container = create_overlay_container(document, OverlayKind::Accessibility)?;
        container.set_id(&scope.container_id());
        let (root, attached) =
            attach_overlay_container(canvas, document, &container, OverlayKind::Accessibility)?;
        let shared = Rc::new(AriaShared {
            page: start.page.clone(),
            container,
            scope,
            tree: RefCell::new(AriaTree::default()),
            syncing_focus: Cell::new(false),
        });
        let reposition_shared = Rc::downgrade(&shared);
        let reposition_frame = Rc::new(AnimationFrames::new(start.page.window(), move |_| {
            if let Some(shared) = reposition_shared.upgrade() {
                shared.reposition_all_bounds();
            }
        }));
        let listeners = install_listeners(&start, &shared, &reposition_frame)?;
        (start.on_accessibility_active)(true);
        Ok(StartedMirror {
            mirror: Box::new(Self {
                shared,
                owns_focus: start.owns_focus,
                on_accessibility_active: start.on_accessibility_active,
                listeners,
                reposition_frame: Some(reposition_frame),
                attached: Some(attached),
            }),
            root: Some(root),
        })
    }
}

impl DomMirror for AriaDomMirror {
    fn apply_aria(&mut self, mutation: AriaMutation) {
        let shared = &self.shared;
        let owns_focus = self.owns_focus.as_ref();
        match mutation {
            AriaMutation::CreateElement(node) => shared.create_element(node, owns_focus),
            AriaMutation::RemoveElement(node) => shared.remove_element(node, owns_focus),
            AriaMutation::SetRoot(node) => shared.set_root(node, owns_focus),
            AriaMutation::SetParentAndOrder {
                node,
                parent,
                index,
            } => shared.set_parent_and_order(node, parent, index, owns_focus),
            AriaMutation::SetRole { node, role } => {
                shared.set_optional_attribute(node, "role", role);
            }
            AriaMutation::SetLabel { node, label } => {
                shared.set_optional_attribute(node, "aria-label", label.as_deref());
            }
            AriaMutation::SetText { node, text } => shared.set_text(node, text.as_deref()),
            AriaMutation::SetRoleDescription {
                node,
                role_description,
            } => shared.set_optional_attribute(
                node,
                "aria-roledescription",
                role_description.as_deref(),
            ),
            AriaMutation::SetDescription { node, description } => {
                shared.set_optional_attribute(node, "aria-description", description.as_deref());
            }
            AriaMutation::SetDescribedBy { node, described_by } => {
                shared.set_id_list_attribute(node, "aria-describedby", &described_by);
            }
            AriaMutation::SetControls { node, controls } => {
                shared.set_id_list_attribute(node, "aria-controls", &controls);
            }
            AriaMutation::SetPositionInSet {
                node,
                position_in_set,
            } => shared.set_usize_attribute(node, "aria-posinset", position_in_set),
            AriaMutation::SetSizeOfSet { node, size_of_set } => {
                shared.set_usize_attribute(node, "aria-setsize", size_of_set);
            }
            AriaMutation::SetLevel { node, level } => {
                shared.set_usize_attribute(node, "aria-level", level);
            }
            AriaMutation::SetValueText { node, value_text } => {
                shared.set_optional_attribute(node, "aria-valuetext", value_text.as_deref());
            }
            AriaMutation::SetValueRange { node, value_range } => {
                shared.set_value_range(node, value_range);
            }
            AriaMutation::SetChecked { node, checked } => {
                shared.set_optional_attribute(node, "aria-checked", checked);
            }
            AriaMutation::SetExpanded { node, expanded } => {
                shared.set_bool_attribute(node, "aria-expanded", expanded);
            }
            AriaMutation::SetSelected { node, selected } => {
                shared.set_bool_attribute(node, "aria-selected", selected);
            }
            AriaMutation::SetDisabled { node, disabled } => {
                shared.set_flag_attribute(node, "aria-disabled", disabled);
            }
            AriaMutation::SetReadOnly { node, read_only } => {
                shared.set_flag_attribute(node, "aria-readonly", read_only);
            }
            AriaMutation::SetRequired { node, required } => {
                shared.set_flag_attribute(node, "aria-required", required);
            }
            AriaMutation::SetInvalid { node, invalid } => {
                shared.set_optional_attribute(node, "aria-invalid", invalid);
            }
            AriaMutation::SetBusy { node, busy } => {
                shared.set_flag_attribute(node, "aria-busy", busy);
            }
            AriaMutation::SetModal { node, modal } => {
                shared.set_flag_attribute(node, "aria-modal", modal);
            }
            AriaMutation::SetLiveRegion { node, live } => {
                shared.set_optional_attribute(node, "aria-live", live);
            }
            AriaMutation::SetBoundsCss { node, bounds } => shared.set_bounds(node, bounds),
            AriaMutation::SetFocus(target) => shared.set_focus(target, owns_focus),
        }
    }

    fn update_layout(&mut self) {
        self.shared.reposition_all_bounds();
    }
}

impl Drop for AriaDomMirror {
    fn drop(&mut self) {
        self.listeners.clear();
        drop(self.reposition_frame.take());
        self.shared.return_focus_to_canvas_if_inside(
            self.shared.container.as_ref(),
            FocusClearReason::DetachingMirror,
        );
        self.shared.clear_tree();
        drop(self.attached.take());
        (self.on_accessibility_active)(false);
    }
}

fn claim_aria_scope(document: &Document) -> AriaIdScope {
    loop {
        let scope = AriaIdScope::new(next_mirror_instance());
        if document.get_element_by_id(&scope.container_id()).is_none() {
            return scope;
        }
    }
}

fn next_mirror_instance() -> u64 {
    NEXT_ARIA_MIRROR.with(|counter| {
        let current = counter.get();
        counter.set(current.wrapping_add(1));
        current
    })
}
