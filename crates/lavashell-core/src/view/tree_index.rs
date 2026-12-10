// SPDX-License-Identifier: GPL-3.0-only
use super::paint::graft::grafted_namespace;
use crate::ui::{InputKind, Node, NodeId};
use crate::window::WindowRegion;
use std::collections::HashMap;
use std::num::NonZeroU64;

#[derive(Clone, Default)]
pub(super) struct TreeIndex {
    revision: Option<NonZeroU64>,
    by_id: HashMap<NodeId, usize>,
    components: Vec<usize>,
    modals: Vec<usize>,
    semantics_providers: Vec<usize>,
    grafts: Vec<usize>,
    crossings: Vec<usize>,
    pointer_stops: Vec<usize>,
    has_user_select: bool,
    frame_region: Option<usize>,
}

impl TreeIndex {
    pub fn build(nodes: &[Node], revision: Option<NonZeroU64>) -> Self {
        let mut index = Self {
            revision,
            by_id: HashMap::with_capacity(nodes.len()),
            components: Vec::new(),
            modals: Vec::new(),
            semantics_providers: Vec::new(),
            grafts: Vec::new(),
            crossings: Vec::new(),
            pointer_stops: Vec::new(),
            has_user_select: false,
            frame_region: None,
        };
        index.rebuild(nodes, revision);
        index
    }

    pub fn rebuild(&mut self, nodes: &[Node], revision: Option<NonZeroU64>) {
        self.revision = revision;
        self.by_id.clear();
        self.by_id.reserve(nodes.len());
        self.components.clear();
        self.modals.clear();
        self.semantics_providers.clear();
        self.grafts.clear();
        self.crossings.clear();
        self.pointer_stops.clear();
        self.has_user_select = false;
        self.frame_region = None;
        for (i, node) in nodes.iter().enumerate() {
            let _first_index_of_node_id = self.by_id.entry(node.id).or_insert(i);
            if node.component.is_some() {
                self.components.push(i);
            }
            if node.modal {
                self.modals.push(i);
            }
            if node.semantics_provider.is_some() {
                self.semantics_providers.push(i);
            }
            if grafted_namespace(node).is_some() {
                self.grafts.push(i);
            }
            if !node.crossings.is_empty() {
                self.crossings.push(i);
            }
            if node.input_propagation.stops(InputKind::Pointer) {
                self.pointer_stops.push(i);
            }
            if node.user_select.is_some() {
                self.has_user_select = true;
            }
            if self.frame_region.is_none() && node.window_region == Some(WindowRegion::Frame) {
                self.frame_region = Some(i);
            }
        }
    }

    pub fn revision(&self) -> Option<NonZeroU64> {
        self.revision
    }

    pub fn index_of(&self, id: NodeId) -> Option<usize> {
        self.by_id.get(&id).copied()
    }

    pub fn components(&self) -> &[usize] {
        &self.components
    }

    pub fn modals(&self) -> &[usize] {
        &self.modals
    }

    pub fn semantics_providers(&self) -> &[usize] {
        &self.semantics_providers
    }

    pub fn grafts(&self) -> &[usize] {
        &self.grafts
    }

    pub fn crossings(&self) -> &[usize] {
        &self.crossings
    }

    pub fn pointer_stops(&self) -> &[usize] {
        &self.pointer_stops
    }

    pub fn has_user_select(&self) -> bool {
        self.has_user_select
    }

    pub fn frame_region(&self) -> Option<usize> {
        self.frame_region
    }

    pub fn node_fingerprint(node: &Node) -> NodeIndexFingerprint {
        let mut flags = 0_u8;
        if node.component.is_some() {
            flags |= 1 << 0;
        }
        if node.modal {
            flags |= 1 << 1;
        }
        if node.semantics_provider.is_some() {
            flags |= 1 << 2;
        }
        if grafted_namespace(node).is_some() {
            flags |= 1 << 3;
        }
        if !node.crossings.is_empty() {
            flags |= 1 << 4;
        }
        if node.input_propagation.stops(InputKind::Pointer) {
            flags |= 1 << 5;
        }
        if node.window_region == Some(WindowRegion::Frame) {
            flags |= 1 << 6;
        }
        NodeIndexFingerprint {
            id: node.id,
            flags,
            user_select: node.user_select,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct NodeIndexFingerprint {
    id: NodeId,
    flags: u8,
    user_select: Option<bool>,
}
