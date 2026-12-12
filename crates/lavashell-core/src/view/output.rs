// SPDX-License-Identifier: GPL-3.0-only
mod canvas;
#[cfg(test)]
mod canvas_tests;
mod shown;

pub(super) use canvas::{Canvas, Scope};
pub(super) use shown::{Shown, ShownFrame};

use crate::geometry::Point;
use crate::scene::tree::{Group, GroupValues, ImageLeaf, NamespaceId, Slot, StreamLeaf};
use crate::scene::{Affine, DrawCommand};
use crate::ui::NodeId;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) enum Painted {
    Leaf(PaintedLeaf),
    Scope {
        values: GroupValues,
        items: Vec<Painted>,
    },
    Group {
        id: GroupId,
        group: Group,
        items: Arc<[Painted]>,
    },
    ComponentSlot(NodeId),
}

pub(super) struct PlacedComponent {
    pub group: Group,
    pub items: Arc<[Painted]>,
}

#[derive(Default)]
pub(super) struct ComponentSlots {
    placed: HashMap<NodeId, PlacedComponent>,
    order: Vec<NodeId>,
}

impl ComponentSlots {
    pub fn clear(&mut self) {
        self.placed.clear();
        self.order.clear();
    }

    pub fn insert(&mut self, id: NodeId, placed: PlacedComponent) {
        let _previous_slot_in_same_frame = self.placed.insert(id, placed);
        self.order.push(id);
    }

    pub fn get(&self, id: NodeId) -> Option<&PlacedComponent> {
        self.placed.get(&id)
    }

    pub fn order(&self) -> &[NodeId] {
        &self.order
    }
}

pub(super) enum PaintedLeaf {
    Commands(Arc<[DrawCommand]>),
    Canvas {
        node: NodeId,
        commands: Arc<[DrawCommand]>,
    },
    Image(ImageLeaf),
    Stream(StreamLeaf),
    Graft(NamespaceId),
}

#[derive(Clone, PartialEq)]
pub(super) struct GroupSlots {
    pub transform: Slot<Affine>,
    pub opacity: Slot<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum GroupId {
    Component(NodeId),
    Presence(NodeId),
    Animated { node: NodeId, step: usize },
    Content(NodeId),
    Above(NodeId),
    Flight(NodeId),
}

pub(super) fn placed_at(position: Point) -> Group {
    GroupValues {
        transform: Affine::translate(position),
        ..GroupValues::default()
    }
    .into()
}
