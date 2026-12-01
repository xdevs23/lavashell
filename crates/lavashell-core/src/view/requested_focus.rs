// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use crate::focus_request::{FocusRequest, FocusRequests};
use crate::ui::{Node, NodeId, NodeTag};

impl View {
    #[must_use]
    pub fn focus_requests(&self) -> FocusRequests {
        self.focus_requests.clone()
    }

    pub(super) fn apply_focus_request_to_current_tree(&mut self) {
        if self.composition_is_current() {
            self.apply_focus_request();
        }
    }

    pub(super) fn apply_focus_request(&mut self) {
        let Some(request) = self.focus_requests.take() else {
            return;
        };
        let target = match request {
            FocusRequest::Cleared => None,
            FocusRequest::Tagged(tag) => {
                let Some(node) = self.focusable_node_tagged(&tag) else {
                    return;
                };
                Some(node)
            }
        };
        self.redraw |= self.routing.focus.node() != target;
        self.routing.focus.move_to(target);
    }

    fn composition_is_current(&self) -> bool {
        !self.nodes.is_empty()
            && !self.scope.is_dirty()
            && !self.nodes.iter().any(Node::component_is_dirty)
    }

    fn focusable_node_tagged(&self, tag: &NodeTag) -> Option<NodeId> {
        (self.nodes.iter())
            .filter(|node| node.tag.as_ref() == Some(tag))
            .map(|node| node.id)
            .find(|&id| self.routing.takes_focus(id))
    }
}
