// SPDX-License-Identifier: GPL-3.0-only
mod canvas;
#[cfg(test)]
mod canvas_tests;
mod shown;

pub(super) use canvas::{Canvas, Scope};
pub(super) use shown::Shown;

use crate::geometry::Point;
use crate::scene::tree::{Group, GroupValues, ImageLeaf, NamespaceId, Slot, StreamLeaf};
use crate::scene::{Affine, DrawCommand};
use crate::ui::NodeId;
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
