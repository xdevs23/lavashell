// SPDX-License-Identifier: GPL-3.0-only
use super::{ApplyError, Namespace, NamespaceId, NodeKey, SceneNodeId, SceneTree, TreeId};
use lavashell_ids::{IdCounter, IdsExhausted, UniqueId};
use std::sync::Arc;

pub struct NamespaceIds(IdCounter);

impl Default for NamespaceIds {
    fn default() -> Self {
        Self(IdCounter::after(SceneTree::ROOT.0))
    }
}

impl NamespaceIds {
    pub fn next_id(&mut self) -> Result<NamespaceId, IdsExhausted> {
        self.0.next_id().map(NamespaceId)
    }
}

impl SceneTree {
    pub fn create_namespace(&mut self, id: NamespaceId) -> Result<(), ApplyError> {
        if id == Self::ROOT {
            return Err(ApplyError::RootNamespace);
        }
        if self.holds_namespace(id) {
            return Err(ApplyError::DuplicateNamespace(id));
        }
        self.namespaces.0.extend([(id, Namespace::default())]);
        Ok(())
    }

    pub fn clear_namespace(&mut self, id: NamespaceId) -> Result<(), ApplyError> {
        let top = Arc::clone(&self.namespace(id)?.top);
        (top.iter()).try_for_each(|node| self.remove(id, *node))
    }

    pub fn remove_namespace(&mut self, id: NamespaceId) -> Result<(), ApplyError> {
        if id == Self::ROOT {
            return Err(ApplyError::RootNamespace);
        }
        self.clear_namespace(id)?;
        self.namespaces.0.retain(|kept, _| *kept != id);
        Ok(())
    }

    #[must_use]
    pub fn contains(&self, namespace: NamespaceId, id: SceneNodeId) -> bool {
        self.namespaces.node(NodeKey::new(namespace, id)).is_some()
    }

    pub(crate) fn is_grafted(&self, id: NamespaceId) -> bool {
        (self.namespaces.0.get(&id)).is_some_and(|namespace| namespace.grafted_at.is_some())
    }

    pub(crate) fn holds_namespace(&self, id: NamespaceId) -> bool {
        self.namespaces.0.contains_key(&id)
    }

    pub(in crate::scene) fn restart(&mut self) -> Result<(), ApplyError> {
        self.clear_namespace(Self::ROOT)?;
        self.id = TreeId(UniqueId::new());
        Ok(())
    }
}
