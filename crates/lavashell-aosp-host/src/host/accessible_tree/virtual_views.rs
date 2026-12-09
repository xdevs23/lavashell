// SPDX-License-Identifier: GPL-3.0-only
use crate::accessibility::AccessibleView;
use crate::host::AospError;
use accesskit_consumer::{FullNodeId, NodeRef, TreeState};
use lavashell_ids::IdCounter;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct VirtualViews {
    ids: IdCounter,
    nodes: BTreeMap<i32, FullNodeId>,
    views: BTreeMap<FullNodeId, i32>,
}

impl VirtualViews {
    pub(super) fn view_of(&mut self, node: &NodeRef<'_>) -> Result<AccessibleView, AospError> {
        if let Some(view) = self.issued_view_of(node) {
            return Ok(view);
        }
        let issued = (self.ids.next_id()).map_err(AospError::NumberAccessibleView)?;
        let view = i32::try_from(issued).map_err(AospError::AccessibleViewBeyondViewIds)?;
        self.nodes.extend([(view, node.id())]);
        self.views.extend([(node.id(), view)]);
        Ok(AccessibleView::Virtual(view))
    }

    pub(super) fn issued_view_of(&self, node: &NodeRef<'_>) -> Option<AccessibleView> {
        if node.is_root() {
            return Some(AccessibleView::Host);
        }
        (self.views.get(&node.id())).map(|view| AccessibleView::Virtual(*view))
    }

    pub(super) fn node_of<'tree>(
        &self,
        view: AccessibleView,
        tree: &'tree TreeState,
    ) -> Option<NodeRef<'tree>> {
        match view {
            AccessibleView::Host => Some(tree.root()),
            AccessibleView::Virtual(view) => tree.node_by_id(*self.nodes.get(&view)?),
        }
    }

    pub(super) fn knows(&self, view: AccessibleView) -> bool {
        match view {
            AccessibleView::Host => true,
            AccessibleView::Virtual(view) => self.nodes.contains_key(&view),
        }
    }

    #[must_use]
    pub(super) fn forget(&mut self, node: FullNodeId) -> Option<AccessibleView> {
        let view = self.views.remove(&node)?;
        (self.nodes.remove(&view)).map(|_| AccessibleView::Virtual(view))
    }

    pub(super) fn forget_all(&mut self) {
        self.nodes.clear();
        self.views.clear();
    }
}
