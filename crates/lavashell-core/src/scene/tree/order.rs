// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BTreeMap, Content, ContentGeneration, DrawCommand, GroupValues, ImageLeaf, Namespace,
    NamespaceId, Namespaces, NodeKey, Packet, SceneNodeId, SceneTree, StoredKind, StoredNode,
    StreamLeaf,
};
use crate::scene::Affine;
use std::time::Duration;

pub trait PaintVisitor<'a> {
    type Saved;

    fn group(&mut self, key: NodeKey, values: GroupValues, world: Affine) -> Self::Saved;

    fn graft(&mut self, key: NodeKey, namespace: NamespaceId) -> Self::Saved;

    fn leaf(&mut self, leaf: PlacedLeaf<'a>);

    fn exit(&mut self, saved: Self::Saved);
}

enum Step<'a> {
    Group {
        key: NodeKey,
        values: GroupValues,
        world: Affine,
    },
    Graft {
        key: NodeKey,
        namespace: NamespaceId,
    },
    Leaf(PlacedLeaf<'a>),
    Exit,
}

pub struct PlacedLeaf<'a> {
    pub key: NodeKey,
    pub content: LeafContent<'a>,
    pub world: Affine,
}

#[derive(Clone, Copy)]
pub enum LeafContent<'a> {
    Packet(&'a Packet),
    Image(&'a ImageLeaf),
    Stream(&'a StreamLeaf),
}

impl<'a> LeafContent<'a> {
    #[must_use]
    pub fn generation(self) -> ContentGeneration {
        match self {
            Self::Packet(packet) => packet.generation(),
            Self::Image(image) => image.generation(),
            Self::Stream(stream) => stream.generation(),
        }
    }

    #[must_use]
    pub fn commands(self) -> &'a [DrawCommand] {
        match self {
            Self::Packet(packet) => packet.commands(),
            Self::Image(_) | Self::Stream(_) => &[],
        }
    }
}

pub struct PaintOrder<'a> {
    namespaces: &'a BTreeMap<NamespaceId, Namespace>,
    now: Duration,
    levels: Vec<Level<'a>>,
}

struct Level<'a> {
    namespace: NamespaceId,
    nodes: &'a Namespace,
    children: std::slice::Iter<'a, SceneNodeId>,
    world: Affine,
}

#[derive(Clone, Copy)]
pub struct Presented<'a> {
    pub(super) namespaces: &'a Namespaces,
    pub now: Duration,
}

impl Namespaces {
    pub(super) fn at(&self, now: Duration) -> Presented<'_> {
        Presented {
            namespaces: self,
            now,
        }
    }
}

impl<'a> Presented<'a> {
    #[must_use]
    pub fn paint_order(self) -> PaintOrder<'a> {
        PaintOrder::new(&self.namespaces.0, self.now)
    }

    pub fn leaf_commands(self) -> impl Iterator<Item = &'a DrawCommand> {
        (self.paint_order().leaves()).flat_map(|leaf| leaf.content.commands())
    }
}

impl<'a> PaintOrder<'a> {
    pub(super) fn new(namespaces: &'a BTreeMap<NamespaceId, Namespace>, now: Duration) -> Self {
        let mut order = Self {
            namespaces,
            now,
            levels: Vec::new(),
        };
        let root = order.level(SceneTree::ROOT, Affine::IDENTITY);
        order.levels.extend(root);
        order
    }

    pub fn walk<V: PaintVisitor<'a>>(mut self, visitor: &mut V) {
        let mut open = Vec::new();
        while let Some(step) = self.next_step() {
            match step {
                Step::Group { key, values, world } => open.push(visitor.group(key, values, world)),
                Step::Graft { key, namespace } => open.push(visitor.graft(key, namespace)),
                Step::Leaf(leaf) => visitor.leaf(leaf),
                Step::Exit => {
                    if let Some(saved) = open.pop() {
                        visitor.exit(saved);
                    }
                }
            }
        }
    }

    pub fn leaves(mut self) -> impl Iterator<Item = PlacedLeaf<'a>> {
        std::iter::from_fn(move || {
            loop {
                if let Step::Leaf(leaf) = self.next_step()? {
                    return Some(leaf);
                }
            }
        })
    }

    fn level(&self, namespace: NamespaceId, world: Affine) -> Option<Level<'a>> {
        let entered = self.namespaces.get(&namespace)?;
        Some(Level {
            namespace,
            nodes: entered,
            children: entered.top.iter(),
            world,
        })
    }

    fn next_step(&mut self) -> Option<Step<'a>> {
        loop {
            let level = self.levels.last_mut()?;
            let Some(id) = level.children.next() else {
                let _exhausted_level = self.levels.pop();
                return (!self.levels.is_empty()).then_some(Step::Exit);
            };
            let key = NodeKey::new(level.namespace, *id);
            let nodes = level.nodes;
            if let Some(step) = nodes.node(*id).and_then(|node| self.step(key, node)) {
                return Some(step);
            }
        }
    }

    fn step(&mut self, key: NodeKey, node: &'a StoredNode) -> Option<Step<'a>> {
        let level = self.levels.last()?;
        let (nodes, world) = (level.nodes, level.world);
        let placed = |content| {
            Step::Leaf(PlacedLeaf {
                key,
                content,
                world,
            })
        };
        match &node.kind {
            StoredKind::Group { group, children } => {
                let values = group.at(self.now);
                let world = world.then(values.transform);
                self.levels.push(Level {
                    namespace: key.namespace,
                    nodes,
                    children: children.iter(),
                    world,
                });
                Some(Step::Group { key, values, world })
            }
            StoredKind::Leaf(Content::Packet(packet)) => Some(placed(LeafContent::Packet(packet))),
            StoredKind::Leaf(Content::Image(image)) => Some(placed(LeafContent::Image(image))),
            StoredKind::Leaf(Content::Stream(stream)) => Some(placed(LeafContent::Stream(stream))),
            StoredKind::Leaf(Content::Graft(grafted)) => {
                let entered = self.level(*grafted, world)?;
                self.levels.push(entered);
                Some(Step::Graft {
                    key,
                    namespace: *grafted,
                })
            }
        }
    }
}
