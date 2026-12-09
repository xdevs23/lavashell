// SPDX-License-Identifier: GPL-3.0-only
use super::component::{collect_descendants, index_of};
use super::parents::ROOT;
use super::{Hit, InputEvent, View};
use crate::geometry::Point;
use crate::ui::{InputKind, InputPropagation, NodeId};
use std::collections::BTreeSet;

pub(super) enum Delivery {
    Unreached,
    Intercepted,
    Bubbling(Bubble),
}

pub(super) struct Bubble {
    target: usize,
    ancestors: Vec<usize>,
}

impl Bubble {
    pub fn target(&self) -> usize {
        self.target
    }

    pub fn nodes(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.target).chain(self.ancestors.iter().rev().copied())
    }

    pub fn contains(&self, index: usize) -> bool {
        self.target == index || self.ancestors.contains(&index)
    }

    fn above_target(mut self) -> Option<Self> {
        let target = self.ancestors.pop()?;
        Some(Self {
            target,
            ancestors: self.ancestors,
        })
    }
}

struct Descent {
    walked: Vec<usize>,
    blocked: bool,
}

impl View {
    pub(super) fn deliver(
        &mut self,
        target: usize,
        input: &InputEvent,
        kind: InputKind,
    ) -> Delivery {
        let descent = self.descent_of(target, kind);
        if self.intercepted(&descent, input) {
            return Delivery::Intercepted;
        }
        self.bubble_of(descent)
            .map_or(Delivery::Unreached, Delivery::Bubbling)
    }

    pub(super) fn intercepts_on_the_way_to(
        &mut self,
        target: usize,
        input: &InputEvent,
        kind: InputKind,
    ) -> bool {
        let descent = self.descent_of(target, kind);
        self.intercepted(&descent, input)
    }

    pub(super) fn deliver_to_focus(&mut self, input: &InputEvent, kind: InputKind) -> Delivery {
        match self.focused_index() {
            Some(index) => self.deliver(index, input, kind),
            None => self.intercept_unfocused(input, kind),
        }
    }

    pub(super) fn deliver_at(
        &mut self,
        at: Point,
        input: &InputEvent,
        kind: InputKind,
    ) -> Delivery {
        let hit = self.routing.hit_at(at).map(|hit| hit.id);
        match hit.and_then(|id| index_of(&self.nodes, id)) {
            Some(index) => self.deliver(index, input, kind),
            None => Delivery::Unreached,
        }
    }

    fn intercept_unfocused(&mut self, input: &InputEvent, kind: InputKind) -> Delivery {
        let intercepted = (self.ancestor_of_all_input())
            .is_some_and(|ancestor| self.intercepts_on_the_way_to(ancestor, input, kind));
        if intercepted {
            Delivery::Intercepted
        } else {
            Delivery::Unreached
        }
    }

    pub(super) fn focus_bubble(&self, kind: InputKind) -> Option<Bubble> {
        self.bubble_of(self.descent_of(self.focused_index()?, kind))
    }

    pub(super) fn bubble_above(&self, index: usize, kind: InputKind) -> Option<Bubble> {
        let bubble = self.bubble_of(self.descent_of(index, kind))?;
        (bubble.target == index).then(|| bubble.above_target())?
    }

    pub(super) fn reaches(&self, index: usize, kind: InputKind) -> bool {
        (self.bubble_of(self.descent_of(index, kind))).is_some_and(|bubble| bubble.target == index)
    }

    pub(super) fn input_target_at(&self, at: Point, kind: InputKind) -> Option<NodeId> {
        self.input_target_of(self.routing.hit_at(at)?.id, kind)
    }

    pub(super) fn pointer_hit_at(&self, at: Point) -> Option<&Hit> {
        let hit = self.routing.hit_at(at)?;
        (self.input_target_of(hit.id, InputKind::Pointer) == Some(hit.id)).then_some(hit)
    }

    fn input_target_of(&self, hit: NodeId, kind: InputKind) -> Option<NodeId> {
        let index = index_of(&self.nodes, hit)?;
        Some(self.nodes[self.bubble_of(self.descent_of(index, kind))?.target].id)
    }

    pub(super) fn input_disabled(&self, index: usize) -> bool {
        self.bubble_of(self.descent(index, |_| false)).is_none()
    }

    pub(super) fn nodes_beneath_pointer_stops(&self) -> BTreeSet<NodeId> {
        let mut beneath = BTreeSet::new();
        let stopping =
            (self.nodes.iter()).filter(|node| node.input_propagation.stops(InputKind::Pointer));
        for child in stopping.flat_map(|node| &node.children) {
            collect_descendants(&self.nodes, *child, &mut beneath);
        }
        beneath
            .into_iter()
            .map(|index| self.nodes[index].id)
            .collect()
    }

    fn focused_index(&self) -> Option<usize> {
        index_of(&self.nodes, self.routing.focus.node()?)
    }

    fn ancestor_of_all_input(&self) -> Option<usize> {
        let scope = match self.routing.modal_root {
            Some(modal) => index_of(&self.nodes, modal)?,
            None => (!self.nodes.is_empty()).then_some(ROOT)?,
        };
        let only_child = |&index: &usize| match self.nodes[index].children.as_slice() {
            [only] => Some(*only),
            _ => None,
        };
        std::iter::successors(Some(scope), only_child).last()
    }

    fn intercepted(&mut self, descent: &Descent, input: &InputEvent) -> bool {
        let intercepted = (descent.walked.iter())
            .flat_map(|&index| self.nodes[index].input_propagation.intercepts())
            .any(|intercept| intercept.borrow_mut()(input));
        self.redraw |= intercepted;
        intercepted
    }

    fn descent_of(&self, target: usize, kind: InputKind) -> Descent {
        self.descent(target, |propagation| propagation.stops(kind))
    }

    fn descent(&self, target: usize, stops: impl Fn(&InputPropagation) -> bool) -> Descent {
        let path: Vec<usize> = self.parents.ancestry(target).collect();
        let mut walked = Vec::with_capacity(path.len());
        for index in path.into_iter().rev() {
            if self.blocks_input(index) {
                return Descent {
                    walked,
                    blocked: true,
                };
            }
            walked.push(index);
            if stops(&self.nodes[index].input_propagation) {
                break;
            }
        }
        Descent {
            walked,
            blocked: false,
        }
    }

    fn bubble_of(&self, descent: Descent) -> Option<Bubble> {
        if descent.blocked {
            return None;
        }
        let mut walked = descent.walked;
        let modal_from = match self.routing.modal_root {
            Some(modal) => (walked.iter()).position(|&index| self.nodes[index].id == modal)?,
            None => 0,
        };
        let mut ancestors = walked.split_off(modal_from);
        let target = ancestors.pop()?;
        Some(Bubble { target, ancestors })
    }
}
