// SPDX-License-Identifier: GPL-3.0-only
use super::{Change, NamespaceId, Node, SceneNodeId, SceneTree, StoredKind};
use std::num::TryFromIntError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RebuildError {
    #[error("the tree has no namespace {0}")]
    UnknownNamespace(NamespaceId),
    #[error("the namespace lists node {0} without holding it")]
    UnknownNode(SceneNodeId),
    #[error("a group has {children} children, more than an insert index can address")]
    ChildrenPastIndex {
        children: usize,
        #[source]
        source: TryFromIntError,
    },
}

impl SceneTree {
    pub fn rebuilding_changes(&self, namespace: NamespaceId) -> Result<Vec<Change>, RebuildError> {
        let target =
            (self.namespaces.0.get(&namespace)).ok_or(RebuildError::UnknownNamespace(namespace))?;
        let mut changes = Vec::new();
        let mut parents: Vec<(Option<SceneNodeId>, &[SceneNodeId])> =
            vec![(None, target.top.as_slice())];
        while let Some((parent, children)) = parents.pop() {
            for (position, id) in children.iter().enumerate() {
                let index =
                    u32::try_from(position).map_err(|source| RebuildError::ChildrenPastIndex {
                        children: children.len(),
                        source,
                    })?;
                let stored = target.node(*id).ok_or(RebuildError::UnknownNode(*id))?;
                let node = match &stored.kind {
                    StoredKind::Group { group, children } => {
                        parents.push((Some(*id), children.as_slice()));
                        Node::Group(group.clone())
                    }
                    StoredKind::Leaf(content) => Node::Leaf(content.clone()),
                };
                changes.push(Change::Insert {
                    id: *id,
                    parent,
                    index,
                    node,
                });
            }
        }
        Ok(changes)
    }
}
