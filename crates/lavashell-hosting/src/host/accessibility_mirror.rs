// SPDX-License-Identifier: GPL-3.0-only
use super::arrival::ArrivedAccessibility;
use super::{GuestDetached, MalformedAccessibility};
use lavashell_core::accessibility::{AccessibilityTree, AccessibleNode};
use lavashell_core::ui::NodeId;
use lavashell_hosting_protocol::{AccessibilityChange, AccessibilityRevision, UpdateBase};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

pub(super) struct MirroredAccessibility {
    tree: AccessibilityTree,
    awaiting_snapshot: bool,
}

impl Default for MirroredAccessibility {
    fn default() -> Self {
        Self {
            tree: AccessibilityTree::default(),
            awaiting_snapshot: true,
        }
    }
}

impl MirroredAccessibility {
    pub(super) fn apply(
        &mut self,
        arrived: ArrivedAccessibility,
        accept_snapshot: bool,
    ) -> Result<AccessibilityRevision, GuestDetached> {
        if let UpdateBase::Empty = arrived.base {
            self.tree.nodes.clear();
            if accept_snapshot {
                self.awaiting_snapshot = false;
            }
        }
        for change in arrived.changes {
            match change {
                AccessibilityChange::Set(node) => {
                    self.tree.nodes.extend([(node.id, *node)]);
                }
                AccessibilityChange::Remove(id) => {
                    drop(self.tree.nodes.remove(&id));
                }
            }
        }
        validate_tree(&self.tree.nodes, arrived.root)
            .map_err(GuestDetached::InvalidAccessibility)?;
        self.tree.root = arrived.root;
        self.tree.focus = arrived.focus.filter(|id| self.tree.nodes.contains_key(id));
        self.tree.revision = self.tree.revision.wrapping_add(1);
        Ok(arrived.revision)
    }

    pub(super) fn revision(&self) -> Option<u64> {
        (!self.awaiting_snapshot && !self.tree.nodes.is_empty()).then_some(self.tree.revision)
    }

    pub(super) fn tree(&self) -> Option<AccessibilityTree> {
        (!self.awaiting_snapshot && !self.tree.nodes.is_empty()).then(|| self.tree.clone())
    }

    pub(super) fn hide(&mut self) {
        self.awaiting_snapshot = true;
    }

    pub(super) fn clear(&mut self) {
        self.tree.nodes.clear();
        self.tree.focus = None;
        self.tree.revision = self.tree.revision.wrapping_add(1);
        self.awaiting_snapshot = true;
    }
}

fn validate_tree(
    nodes: &BTreeMap<NodeId, AccessibleNode>,
    root: NodeId,
) -> Result<(), MalformedAccessibility> {
    if nodes.is_empty() {
        return Ok(());
    }
    if !nodes.contains_key(&root) {
        return Err(MalformedAccessibility::MissingRoot(root));
    }
    let mut visited = BTreeSet::from([root]);
    let mut stack = vec![root];
    while let Some(parent) = stack.pop() {
        if let Some(node) = nodes.get(&parent) {
            for &child in &node.children {
                if !nodes.contains_key(&child) {
                    return Err(MalformedAccessibility::DanglingChild { parent, child });
                }
                if !visited.insert(child) {
                    return Err(MalformedAccessibility::DuplicateChild { parent, child });
                }
                stack.push(child);
            }
        }
    }
    if visited.len() != nodes.len()
        && let Some(&orphan) = nodes.keys().find(|id| !visited.contains(id))
    {
        return Err(MalformedAccessibility::OrphanedNode(orphan));
    }
    for (&id, node) in nodes {
        let targets = node
            .relations
            .labelled_by
            .iter()
            .chain(&node.relations.described_by)
            .chain(&node.relations.controls)
            .chain(&node.relations.error_message)
            .chain(node.relations.member_of.iter());
        for &target in targets {
            if !nodes.contains_key(&target) {
                return Err(MalformedAccessibility::DanglingRelation { node: id, target });
            }
        }
        if let Some(text) = &node.text {
            for run in &text.runs {
                let char_count = run.text.chars().count();
                let start_overflowed = run.start.checked_add(char_count).is_none();
                let lengths_overflowed = run
                    .selectable_lengths
                    .iter()
                    .try_fold(0usize, |total, &length| total.checked_add(length))
                    .is_none();
                if start_overflowed || lengths_overflowed {
                    return Err(MalformedAccessibility::InvalidTextRun { node: id });
                }
            }
        }
    }
    Ok(())
}
