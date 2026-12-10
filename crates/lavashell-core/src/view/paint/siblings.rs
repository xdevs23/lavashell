// SPDX-License-Identifier: GPL-3.0-only
use super::Inherited;
use super::culling::Culling;
use crate::geometry::Point;
use crate::scene::Transform;
use crate::ui::NodeId;
use crate::view::layout::{child_is_shown, shown_children};
use crate::view::{TextMeasurer, View};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct ChildPaint<'a> {
    pos: Point,
    transform: Transform,
    inherited: Inherited<'a>,
    culling: Culling,
}

#[derive(Clone, Copy)]
enum Slot {
    Live(usize),
    Leaving(NodeId),
}

#[derive(Clone, Copy)]
struct Sibling {
    position: usize,
    id: NodeId,
    can_exit: bool,
}

#[derive(Default)]
pub(in crate::view) struct SiblingOrders(BTreeMap<NodeId, Vec<NodeId>>);

impl SiblingOrders {
    pub fn remove(&mut self, parent: NodeId) {
        let _order_of_a_removed_parent = self.0.remove(&parent);
    }

    pub fn children(&self, parent: NodeId) -> &[NodeId] {
        self.0.get(&parent).map_or(&[], Vec::as_slice)
    }

    fn order(
        &mut self,
        parent: NodeId,
        children: impl Iterator<Item = Sibling> + Clone,
        is_leaving: impl Fn(NodeId) -> bool,
    ) -> Option<Vec<Slot>> {
        let previous = self.0.remove(&parent).unwrap_or_default();
        let can_exit = children.clone().any(|child| child.can_exit);
        if !can_exit && !previous.iter().any(|id| is_leaving(*id)) {
            return None;
        }
        let present: BTreeSet<NodeId> = children.clone().map(|child| child.id).collect();
        let mut followers = BTreeMap::new();
        let mut anchor = None;
        for &id in &previous {
            if present.contains(&id) {
                anchor = Some(id);
            } else if is_leaving(id) {
                let _no_other_follower_of_the_anchor = followers.insert(anchor, id);
                anchor = Some(id);
            }
        }
        let (mut slots, mut painted) = (Vec::new(), Vec::new());
        let ids = children.map(|child| Some((child.position, child.id)));
        for start in std::iter::once(None).chain(ids) {
            let mut anchor = None;
            if let Some((child, id)) = start {
                slots.push(Slot::Live(child));
                painted.push(id);
                anchor = Some(id);
            }
            while let Some(id) = followers.remove(&anchor) {
                slots.push(Slot::Leaving(id));
                painted.push(id);
                anchor = Some(id);
            }
        }
        let _order_of_the_previous_paint = self.0.insert(parent, painted);
        Some(slots)
    }

    pub fn leaving_under(
        &self,
        parents: impl Iterator<Item = NodeId>,
        is_leaving: impl Fn(NodeId) -> bool,
    ) -> Vec<NodeId> {
        parents
            .filter_map(|parent| self.0.get(&parent))
            .flatten()
            .copied()
            .filter(|id| is_leaving(*id))
            .collect()
    }
}

impl View {
    pub(super) fn paint_children(
        &mut self,
        index: usize,
        pos: Point,
        transform: Transform,
        inherited: Inherited,
        text: &mut impl TextMeasurer,
    ) {
        let culling = inherited.culling.in_frame(transform);
        let child_paint = ChildPaint {
            pos,
            transform,
            inherited,
            culling,
        };
        if let Some(order) = self.sibling_order(index) {
            for slot in order {
                match slot {
                    Slot::Live(child) => self.paint_live_child(index, child, child_paint, text),
                    Slot::Leaving(leaving) => {
                        let inherited = Inherited {
                            culling: Culling::Off,
                            ..inherited
                        };
                        self.paint_departure(leaving, pos, transform, inherited, text);
                    }
                }
            }
            return;
        }
        let count = self.nodes[index].children.len();
        for child in 0..count {
            let node = self.nodes[index].children[child];
            if child_is_shown(&self.layout, node) {
                self.paint_live_child(index, child, child_paint, text);
            }
        }
    }

    fn paint_live_child(
        &mut self,
        parent: usize,
        child: usize,
        paint: ChildPaint<'_>,
        text: &mut impl TextMeasurer,
    ) {
        let offset = self.layout[parent].children[child];
        let position = paint.pos.offset(offset.x, offset.y);
        let node = self.nodes[parent].children[child];
        match self.offscreen(node, position, paint.pos, paint.culling) {
            Some(offscreen) => {
                self.place_offscreen(offscreen, paint.transform, paint.inherited.clips);
            }
            None => self.paint(
                node,
                position,
                paint.pos,
                paint.transform,
                paint.inherited,
                text,
            ),
        }
    }

    fn sibling_order(&mut self, index: usize) -> Option<Vec<Slot>> {
        let nodes = &self.nodes;
        let shown = shown_children(nodes, &self.layout, index);
        let children = shown.map(|(position, child)| Sibling {
            position,
            id: nodes[child].id,
            can_exit: nodes[child].transition.is_some_and(|t| t.exits()),
        });
        let transitions = &self.transitions;
        self.painting
            .sibling_orders
            .order(nodes[index].id, children, |id| transitions.is_leaving(id))
    }
}
