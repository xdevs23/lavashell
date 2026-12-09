// SPDX-License-Identifier: GPL-3.0-only
use super::accessible_nodes::{exposed, exposed_parent, utf16_selection};
use super::virtual_views::VirtualViews;
use crate::accessibility::{AccessibleChange, AccessibleView};
use crate::host::AospError;
use accesskit::Live;
use accesskit_consumer::{FullNodeId, NodeRef, TreeChangeHandler, TreeState};
use lavashell_core::input_method::utf16::utf16_length;
use std::collections::BTreeSet;

pub(super) struct CollectedChanges<'views> {
    views: &'views mut VirtualViews,
    content: BTreeSet<AccessibleView>,
    edits: Vec<(AccessibleView, Vec<AccessibleChange>)>,
    focused: Option<AccessibleView>,
    removed: Vec<FullNodeId>,
    failure: Option<AospError>,
}

pub(super) struct Collected {
    pub(super) changes: Vec<AccessibleChange>,
    pub(super) forgotten: BTreeSet<AccessibleView>,
}

impl<'views> CollectedChanges<'views> {
    pub(super) fn new(views: &'views mut VirtualViews) -> Self {
        Self {
            views,
            content: BTreeSet::new(),
            edits: Vec::new(),
            focused: None,
            removed: Vec::new(),
            failure: None,
        }
    }

    pub(super) fn finish(self, tree: &TreeState) -> Result<Collected, AospError> {
        let Self {
            views,
            content,
            mut edits,
            focused,
            removed,
            failure,
        } = self;
        if let Some(failure) = failure {
            return Err(failure);
        }
        let forgotten: BTreeSet<_> = (removed.into_iter())
            .filter_map(|node| views.forget(node))
            .collect();
        edits.sort_by_key(|(view, _)| *view);
        let outermost_content = (content.iter().copied())
            .filter(|view| !lies_in_changed_content(views, tree, *view, &content));
        let changes = (outermost_content.map(AccessibleChange::ContentChanged))
            .chain(edits.into_iter().flat_map(|(_, edits)| edits))
            .chain(focused.map(AccessibleChange::Focused))
            .filter(|change| change_view(change).is_none_or(|view| views.knows(view)))
            .collect();
        Ok(Collected { changes, forgotten })
    }

    fn view_of(&mut self, node: &NodeRef<'_>) -> Option<AccessibleView> {
        match self.views.view_of(node) {
            Ok(view) => Some(view),
            Err(failure) => {
                self.failure = self.failure.take().or(Some(failure));
                None
            }
        }
    }

    fn mark_content(&mut self, node: &NodeRef<'_>) {
        if let Some(view) = self.view_of(node) {
            self.content.extend([view]);
        }
    }

    fn mark_parent(&mut self, node: &NodeRef<'_>) {
        match exposed_parent(node) {
            Some(parent) => self.mark_content(&parent),
            None => self.content.extend([AccessibleView::Host]),
        }
    }

    fn record_edits(&mut self, view: AccessibleView, old: &NodeRef<'_>, new: &NodeRef<'_>) {
        let edits: Vec<_> = (text_change(view, old, new).into_iter())
            .chain(selection_change(view, old, new))
            .collect();
        if !edits.is_empty() {
            self.edits.push((view, edits));
        }
    }
}

impl TreeChangeHandler for CollectedChanges<'_> {
    fn node_added(&mut self, node: &NodeRef<'_>) {
        self.mark_parent(node);
    }

    fn node_updated(&mut self, old_node: &NodeRef<'_>, new_node: &NodeRef<'_>) {
        let shown = exposed(new_node);
        let Some(view) = self.view_of(&shown) else {
            return;
        };
        self.content.extend([view]);
        if shown.id() == new_node.id() && new_node.is_text_input() {
            self.record_edits(view, old_node, new_node);
        }
    }

    fn focus_moved(&mut self, _: Option<&NodeRef<'_>>, new_node: Option<&NodeRef<'_>>) {
        self.focused = new_node
            .filter(|focused| !focused.is_root())
            .and_then(|focused| self.view_of(focused));
    }

    fn node_removed(&mut self, node: &NodeRef<'_>) {
        self.mark_parent(node);
        self.removed.push(node.id());
    }
}

fn lies_in_changed_content(
    views: &VirtualViews,
    tree: &TreeState,
    view: AccessibleView,
    content: &BTreeSet<AccessibleView>,
) -> bool {
    (views.node_of(view, tree)).is_some_and(|node| {
        node.live() == Live::Off
            && std::iter::successors(node.parent(), NodeRef::parent)
                .filter_map(|ancestor| views.issued_view_of(&ancestor))
                .any(|ancestor| content.contains(&ancestor))
    })
}

fn change_view(change: &AccessibleChange) -> Option<AccessibleView> {
    match change {
        AccessibleChange::ContentChanged(view)
        | AccessibleChange::Focused(view)
        | AccessibleChange::TextChanged { view, .. }
        | AccessibleChange::SelectionChanged { view, .. } => Some(*view),
        AccessibleChange::AccessibilityFocused(_)
        | AccessibleChange::AccessibilityFocusCleared(_)
        | AccessibleChange::HoverEntered(_)
        | AccessibleChange::HoverExited(_) => None,
    }
}

fn text_change(
    view: AccessibleView,
    old: &NodeRef<'_>,
    new: &NodeRef<'_>,
) -> Option<AccessibleChange> {
    let (before, text) = (old.value()?, new.value()?);
    if before == text {
        return None;
    }
    let start = common_prefix_length(&before, &text);
    let end = common_suffix_length(&before[start..], &text[start..]);
    Some(AccessibleChange::TextChanged {
        view,
        utf16_start: utf16_length(&before[..start])?,
        utf16_removed: utf16_length(&before[start..before.len() - end])?,
        utf16_added: utf16_length(&text[start..text.len() - end])?,
        before,
        text,
    })
}

fn selection_change(
    view: AccessibleView,
    old: &NodeRef<'_>,
    new: &NodeRef<'_>,
) -> Option<AccessibleChange> {
    let selection = utf16_selection(new)?;
    if utf16_selection(old).as_ref() == Some(&selection) {
        return None;
    }
    Some(AccessibleChange::SelectionChanged {
        view,
        text: new.value()?,
        utf16_selection: selection,
    })
}

fn common_prefix_length(before: &str, after: &str) -> usize {
    (before.chars().zip(after.chars()))
        .take_while(|(old, new)| old == new)
        .map(|(character, _)| character.len_utf8())
        .sum()
}

fn common_suffix_length(before: &str, after: &str) -> usize {
    (before.chars().rev().zip(after.chars().rev()))
        .take_while(|(old, new)| old == new)
        .map(|(character, _)| character.len_utf8())
        .sum()
}
