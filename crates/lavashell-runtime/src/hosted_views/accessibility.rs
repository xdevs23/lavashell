// SPDX-License-Identifier: GPL-3.0-only
use super::{Guest, Host, Hosted, HostedViews};
use crate::accessibility::{GraftedAccessibility, GraftedTree, GuestSignature, PublishedSignature};
use lavashell_core::accessibility::{ActionError, ActionOutcome, ActionRequest, IgnoredBecause};
use lavashell_core::scene::tree::NamespaceId;
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::NodeId;
use lavashell_core::view::{GraftNode, View};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

impl HostedViews {
    pub(crate) fn needs_accessible_frame(&self, host: &View) -> bool {
        let mut pending: Vec<_> = self
            .guests_in(host)
            .into_iter()
            .map(|(hosted, _)| hosted)
            .collect();
        let mut visited = BTreeSet::new();
        while let Some(hosted) = pending.pop() {
            if !visited.insert(hosted.namespace) {
                continue;
            }
            if let Guest::View(view) = &hosted.guest {
                let view = view.borrow();
                if view.needs_visual_frame() || view.accessibility().nodes.is_empty() {
                    return true;
                }
                pending.extend(self.guests_in(&view).into_iter().map(|(child, _)| child));
            }
        }
        false
    }

    pub(crate) fn set_accessibility_active_in(&self, surface: SurfaceId, active: bool) {
        for hosted in self.live() {
            if self.surface_of(&hosted) == Some(surface) {
                hosted.set_accessibility_active(active);
            }
        }
    }

    pub(super) fn deactivate_accessibility_tree(&self, root: &Rc<Hosted>) {
        let mut visited = BTreeSet::from([root.namespace]);
        let mut pending = vec![Rc::clone(root)];
        while let Some(hosted) = pending.pop() {
            hosted.set_accessibility_active(false);
            if let Some(view) = hosted.view() {
                let view = view.borrow();
                for namespace in view.grafted_namespaces() {
                    if visited.insert(namespace)
                        && let Some(nested) = self.guest_of(&view, namespace)
                    {
                        pending.push(nested);
                    }
                }
            }
        }
    }

    pub(crate) fn accessibility_signature_for(&self, host: &View) -> PublishedSignature {
        let (host_grafts, guests) = self.walk_accessible_guests(
            host,
            |view, grafts| GuestSignature {
                revision: view.accessibility().revision,
                grafts,
                focused_graft: view.focused_graft(),
            },
            |process| {
                Some(GuestSignature {
                    revision: process.accessibility_revision()?,
                    grafts: BTreeMap::new(),
                    focused_graft: None,
                })
            },
        );
        PublishedSignature {
            host_revision: host.accessibility().revision,
            host_grafts,
            host_focused_graft: host.focused_graft(),
            guests,
        }
    }

    pub(crate) fn accessibility_for<'a>(&self, host: &'a View) -> GraftedAccessibility<'a> {
        let (host_grafts, guests) = self.walk_accessible_guests(
            host,
            |view, grafts| GraftedTree {
                tree: view.accessibility().clone(),
                grafts,
                focused_graft: view.focused_graft(),
            },
            |process| {
                Some(GraftedTree {
                    tree: process.accessibility_tree()?,
                    grafts: BTreeMap::new(),
                    focused_graft: None,
                })
            },
        );
        GraftedAccessibility {
            host: host.accessibility(),
            host_grafts,
            host_focused_graft: host.focused_graft(),
            guests,
        }
    }

    fn walk_accessible_guests<T>(
        &self,
        host: &View,
        mut on_view: impl FnMut(&View, BTreeMap<NodeId, GraftNode>) -> T,
        mut on_process: impl FnMut(&dyn super::ProcessGuest) -> Option<T>,
    ) -> (BTreeMap<NodeId, GraftNode>, BTreeMap<NamespaceId, T>) {
        if host.graft_nodes().is_empty() {
            return (BTreeMap::new(), BTreeMap::new());
        }
        let mut pending = Vec::new();
        let host_grafts = self.owned_graft_nodes(host, &mut pending);
        let mut guests = BTreeMap::new();
        while let Some(hosted) = pending.pop() {
            let namespace = hosted.namespace;
            if guests.contains_key(&namespace) {
                continue;
            }
            match &hosted.guest {
                Guest::View(view) => {
                    let mut view = view.borrow_mut();
                    if !view.needs_visual_frame() && view.needs_accessibility_update() {
                        view.update_accessibility();
                    }
                    let grafts = self.owned_graft_nodes(&view, &mut pending);
                    let value = on_view(&view, grafts);
                    guests.extend([(namespace, value)]);
                }
                Guest::Process(process) => {
                    if let Some(value) = on_process(process.as_ref()) {
                        guests.extend([(namespace, value)]);
                    }
                }
            }
        }
        (host_grafts, guests)
    }

    fn owned_graft_nodes(
        &self,
        view: &View,
        pending: &mut Vec<Rc<Hosted>>,
    ) -> BTreeMap<NodeId, GraftNode> {
        let mut owned = BTreeMap::new();
        for (&node_id, &graft) in view.graft_nodes() {
            if let Some(guest) = self.guest_of(view, graft.namespace) {
                owned.extend([(node_id, graft)]);
                pending.push(guest);
            }
        }
        owned
    }

    pub(crate) fn accessibility_action(
        &self,
        namespace: NamespaceId,
        request: ActionRequest,
    ) -> Result<ActionOutcome, ActionError> {
        let Some(hosted) = self.get(namespace) else {
            return Ok(ActionOutcome::Ignored(IgnoredBecause::UnknownTarget));
        };
        match &hosted.guest {
            Guest::View(view) => {
                let outcome = view.borrow_mut().accessibility_action(request)?;
                if outcome == ActionOutcome::Performed {
                    view.borrow_mut().update_accessibility();
                }
                Ok(outcome)
            }
            Guest::Process(process) => Ok(process.accessibility_action(request)),
        }
    }

    pub(crate) fn focus_graft_chain(&self, host: &mut View, target: NamespaceId) -> bool {
        self.apply_along_graft_chain(host, target, View::focus_graft)
    }

    pub(crate) fn reveal_graft_chain(&self, host: &mut View, target: NamespaceId) -> bool {
        self.apply_along_graft_chain(host, target, View::reveal_graft)
    }

    fn apply_along_graft_chain(
        &self,
        host: &mut View,
        target: NamespaceId,
        apply: fn(&mut View, NamespaceId) -> bool,
    ) -> bool {
        let mut chain = vec![target];
        let mut current = target;
        let mut remaining = self.registry.borrow().live.len();
        while let Some(hosted) = self.get(current) {
            match hosted.host.get() {
                Some(Host::Surface(_)) | None => break,
                Some(Host::Hosted(parent)) => {
                    let Some(next_remaining) = remaining.checked_sub(1) else {
                        return false;
                    };
                    remaining = next_remaining;
                    chain.push(parent);
                    current = parent;
                }
            }
        }
        chain.reverse();
        let Some(&outermost) = chain.first() else {
            return false;
        };
        let mut changed = apply(host, outermost);
        for pair in chain.windows(2) {
            if let [parent, child] = *pair
                && let Some(hosted) = self.get(parent)
                && let Some(view) = hosted.view()
            {
                changed |= apply(&mut view.borrow_mut(), child);
            }
        }
        changed
    }
}
