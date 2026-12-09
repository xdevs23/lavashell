// SPDX-License-Identifier: GPL-3.0-only
use super::GuestError;
use lavashell_core::accessibility::{AccessibilityTree, AccessibleNode};
use lavashell_core::ui::NodeId;
use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityHead, AccessibilityRevision, GuestToHost, ListFlow,
    SendProgress, SocketWriteError, SocketWriter, UpdateBase,
};
use lavashell_ids::IdCounter;
use std::collections::BTreeMap;
use std::vec;

#[derive(Clone)]
struct SentTree {
    root: NodeId,
    focus: Option<NodeId>,
    nodes: BTreeMap<NodeId, AccessibleNode>,
}

impl SentTree {
    fn of(tree: &AccessibilityTree) -> Self {
        Self {
            root: tree.root,
            focus: tree.focus,
            nodes: tree.nodes.clone(),
        }
    }
}

pub(super) struct AccessibilityRevisions {
    flow: ListFlow<AccessibilityHead, vec::IntoIter<AccessibilityChange>>,
    numbers: IdCounter,
    active: bool,
    synced_view_revision: Option<u64>,
    sent: Option<SentTree>,
    unsent: Option<(AccessibilityRevision, SentTree)>,
    finished: Option<AccessibilityRevision>,
}

impl AccessibilityRevisions {
    pub(super) fn new() -> Self {
        Self {
            flow: ListFlow::accessibility(),
            numbers: IdCounter::default(),
            active: false,
            synced_view_revision: None,
            sent: None,
            unsent: None,
            finished: None,
        }
    }

    pub(super) const fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.synced_view_revision = None;
        self.sent = None;
        if !active {
            self.unsent = None;
        }
    }

    pub(super) fn pull(&mut self, count: u32) {
        self.flow.pull(count);
    }

    pub(super) fn sync(&mut self, tree: &AccessibilityTree) -> Result<(), GuestError> {
        if !self.active
            || self.flow.has_unsent_revision()
            || self.synced_view_revision == Some(tree.revision)
        {
            return Ok(());
        }
        if tree.nodes.is_empty() && self.sent.is_none() && self.finished.is_none() {
            self.synced_view_revision = Some(tree.revision);
            return Ok(());
        }
        let (base, changes) = if let (Some(finished), Some(previous)) = (self.finished, &self.sent)
        {
            let mut changes = Vec::new();
            for &id in previous.nodes.keys() {
                if !tree.nodes.contains_key(&id) {
                    changes.push(AccessibilityChange::Remove(id));
                }
            }
            for (id, node) in &tree.nodes {
                if previous.nodes.get(id) != Some(node) {
                    changes.push(AccessibilityChange::Set(Box::new(node.clone())));
                }
            }
            if changes.is_empty() && previous.root == tree.root && previous.focus == tree.focus {
                self.synced_view_revision = Some(tree.revision);
                return Ok(());
            }
            (UpdateBase::Previous(finished), changes)
        } else {
            let changes: Vec<_> = tree
                .nodes
                .values()
                .cloned()
                .map(|node| AccessibilityChange::Set(Box::new(node)))
                .collect();
            (UpdateBase::Empty, changes)
        };
        let revision = AccessibilityRevision(
            self.numbers
                .next_id()
                .map_err(GuestError::AccessibilityRevisions)?,
        );
        self.flow
            .replace(
                AccessibilityHead {
                    revision,
                    base,
                    root: tree.root,
                    focus: tree.focus,
                },
                changes.into_iter(),
            )
            .map_err(GuestError::AccessibilityBase)?;
        self.synced_view_revision = Some(tree.revision);
        self.unsent = Some((revision, SentTree::of(tree)));
        Ok(())
    }

    pub(super) fn write_to(
        &mut self,
        writer: &mut SocketWriter<GuestToHost>,
    ) -> Result<SendProgress, SocketWriteError> {
        let sending = writer.write_list(&mut self.flow)?;
        if !self.flow.has_unsent_revision()
            && let Some((revision, snapshot)) = self.unsent.take()
        {
            self.finished = Some(revision);
            self.sent = Some(snapshot);
        }
        Ok(sending)
    }
}
