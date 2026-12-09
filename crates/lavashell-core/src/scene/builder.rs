// SPDX-License-Identifier: GPL-3.0-only
mod grafted;

pub use grafted::GraftedScene;

use super::tree::{ApplyError, Change, NamespaceId, SceneSnapshot, SceneTree};
use lavashell_ids::UniqueId;
use std::collections::BTreeMap;

pub trait ChangeSink {
    type Error: std::error::Error + 'static;

    fn id(&self) -> SinkId;

    fn change(&mut self, change: Change) -> Result<(), Self::Error>;

    fn end_frame(&mut self) -> Result<(), Self::Error>;

    fn restart(&mut self) -> Result<(), Self::Error>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SinkId(UniqueId);

pub struct SceneBuilder {
    id: SinkId,
    tree: SceneTree,
    published: SceneSnapshot,
    grafted: BTreeMap<NamespaceId, SinkId>,
}

impl Default for SceneBuilder {
    fn default() -> Self {
        let tree = SceneTree::default();
        Self {
            id: SinkId::default(),
            published: tree.snapshot(),
            tree,
            grafted: BTreeMap::new(),
        }
    }
}

impl SceneBuilder {
    #[must_use]
    pub fn snapshot(&self) -> SceneSnapshot {
        self.published.clone()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.published.is_empty()
    }

    #[must_use]
    pub fn size(&self) -> usize {
        self.tree.len()
    }

    fn publish(&mut self) {
        self.published = self.tree.snapshot();
    }
}

impl ChangeSink for SceneBuilder {
    type Error = ApplyError;

    fn id(&self) -> SinkId {
        self.id.clone()
    }

    fn change(&mut self, change: Change) -> Result<(), ApplyError> {
        self.tree.apply_change(SceneTree::ROOT, change)
    }

    fn end_frame(&mut self) -> Result<(), ApplyError> {
        self.publish();
        Ok(())
    }

    fn restart(&mut self) -> Result<(), ApplyError> {
        self.tree.restart()
    }
}
