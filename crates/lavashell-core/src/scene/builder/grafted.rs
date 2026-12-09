// SPDX-License-Identifier: GPL-3.0-only
use super::{ChangeSink, SceneBuilder, SinkId};
use crate::scene::tree::{ApplyError, Change, NamespaceId, SceneTree};

pub struct GraftedScene<'a> {
    builder: &'a mut SceneBuilder,
    namespace: NamespaceId,
    id: SinkId,
}

impl SceneBuilder {
    pub fn create_namespace(&mut self, namespace: NamespaceId) -> Result<(), ApplyError> {
        self.tree.create_namespace(namespace)?;
        self.grafted.extend([(namespace, SinkId::default())]);
        Ok(())
    }

    pub fn remove_namespace(&mut self, namespace: NamespaceId) -> Result<(), ApplyError> {
        self.tree.remove_namespace(namespace)?;
        self.grafted.retain(|kept, _| *kept != namespace);
        Ok(())
    }

    pub fn remove_namespaces(&mut self) -> Result<(), ApplyError> {
        let namespaces: Vec<NamespaceId> = self.grafted.keys().copied().collect();
        (namespaces.into_iter()).try_for_each(|namespace| self.remove_namespace(namespace))
    }

    pub fn grafted(&mut self, namespace: NamespaceId) -> Result<GraftedScene<'_>, ApplyError> {
        let id = match self.grafted.get(&namespace) {
            Some(id) => id.clone(),
            None if namespace == SceneTree::ROOT => return Err(ApplyError::RootNamespace),
            None => return Err(ApplyError::UnknownNamespace(namespace)),
        };
        Ok(GraftedScene {
            builder: self,
            namespace,
            id,
        })
    }
}

impl ChangeSink for GraftedScene<'_> {
    type Error = ApplyError;

    fn id(&self) -> SinkId {
        self.id.clone()
    }

    fn change(&mut self, change: Change) -> Result<(), ApplyError> {
        self.builder.tree.apply_change(self.namespace, change)
    }

    fn end_frame(&mut self) -> Result<(), ApplyError> {
        self.builder.publish();
        Ok(())
    }

    fn restart(&mut self) -> Result<(), ApplyError> {
        self.builder.tree.clear_namespace(self.namespace)
    }
}
