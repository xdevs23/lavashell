// SPDX-License-Identifier: GPL-3.0-only
use accesskit::NodeId as NativeId;
use lavashell_core::prelude::NodeId;
use lavashell_core::scene::tree::NamespaceId;
use lavashell_ids::{IdCounter, IdsExhausted};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TreeOwner {
    Host,
    Graft(NamespaceId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Node(TreeOwner, NodeId),
    TextRun(TreeOwner, NodeId, usize),
}

#[derive(Default)]
pub(super) struct Ids {
    counter: IdCounter,
    native: BTreeMap<Key, NativeId>,
    owners: BTreeMap<NativeId, (TreeOwner, NodeId, Option<usize>)>,
}

impl Ids {
    fn intern(&mut self, key: Key) -> Result<NativeId, IdsExhausted> {
        if let Some(&id) = self.native.get(&key) {
            return Ok(id);
        }
        let id = NativeId(self.counter.next_id()?);
        let owner = match key {
            Key::Node(tree, node) => (tree, node, None),
            Key::TextRun(tree, node, run) => (tree, node, Some(run)),
        };
        self.owners.extend([(id, owner)]);
        self.native.extend([(key, id)]);
        Ok(id)
    }

    pub(super) fn scoped(&mut self, owner: TreeOwner) -> ScopedIds<'_> {
        ScopedIds { ids: self, owner }
    }

    pub(super) fn node(&mut self, owner: TreeOwner, id: NodeId) -> Result<NativeId, IdsExhausted> {
        self.intern(Key::Node(owner, id))
    }

    pub(super) fn run(
        &mut self,
        owner: TreeOwner,
        node: NodeId,
        run: usize,
    ) -> Result<NativeId, IdsExhausted> {
        self.intern(Key::TextRun(owner, node, run))
    }

    pub(super) fn owner(&self, id: NativeId) -> Option<(TreeOwner, NodeId, Option<usize>)> {
        self.owners.get(&id).copied()
    }

    pub(super) fn retain(&mut self, live: &BTreeSet<NativeId>) {
        self.native.retain(|_, id| live.contains(id));
        self.owners.retain(|id, _| live.contains(id));
    }
}

pub(super) struct ScopedIds<'a> {
    ids: &'a mut Ids,
    owner: TreeOwner,
}

impl ScopedIds<'_> {
    pub(super) fn node(&mut self, id: NodeId) -> Result<NativeId, IdsExhausted> {
        self.ids.node(self.owner, id)
    }

    pub(super) fn nodes<'a>(
        &mut self,
        ids: impl IntoIterator<Item = &'a NodeId>,
    ) -> Result<Vec<NativeId>, IdsExhausted> {
        ids.into_iter().map(|id| self.node(*id)).collect()
    }

    pub(super) fn run(&mut self, owner: NodeId, run: usize) -> Result<NativeId, IdsExhausted> {
        self.ids.run(self.owner, owner, run)
    }
}
