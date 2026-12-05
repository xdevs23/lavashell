// SPDX-License-Identifier: GPL-3.0-only
use super::group::{OpenGroup, Playback};
use super::outer_layers::PresentedLook;
use super::presence::{PresenceSlots, TransitionSpace};
use crate::geometry::{Point, Rect};
use crate::reactive::Phase;
use crate::scene::Transform;
use crate::ui::{ModifierElement, NodeId};
use crate::view::View;
use crate::view::component::index_of;
use crate::view::moving::{Moving, MovingGroup};
use crate::view::output::{GroupId, GroupSlots};
use crate::view::transition::AnimatedVisual;

#[derive(Clone, Copy)]
pub(in crate::view) struct ViewAnchor {
    pub parent: Transform,
    pub group: Option<GroupId>,
    pub resting: Transform,
    pub laid_out: Point,
}

impl ViewAnchor {
    pub fn space(&self, viewport: Point) -> TransitionSpace {
        TransitionSpace::in_view(self.resting, self.laid_out, viewport)
    }
}

#[derive(PartialEq)]
pub(super) struct VisualInputs {
    pub target: Rect,
    pub playback: Playback,
    pub composed_parent: usize,
}

#[derive(Clone)]
enum PaintedSlots {
    Grouped,
    Flattened(GroupSlots),
}

impl PaintedSlots {
    fn shows(&self, slots: &GroupSlots) -> bool {
        match self {
            Self::Grouped => true,
            Self::Flattened(painted) => painted == slots,
        }
    }
}

#[derive(Clone, Copy)]
enum ParentOutline {
    Untraced,
    Traced,
}

impl ParentOutline {
    fn holds(self, painted: Transform, presented: Transform) -> bool {
        match self {
            Self::Untraced => true,
            Self::Traced => painted == presented,
        }
    }
}

#[derive(Clone)]
pub(in crate::view) struct SharedPresence {
    node: NodeId,
    composed_parent: NodeId,
    target: Rect,
    playback: Playback,
    painted: PaintedSlots,
    outline: ParentOutline,
    look: PresentedLook,
    anchor: ViewAnchor,
    local: Transform,
    resting_local: Transform,
}

impl SharedPresence {
    pub fn inside(self, around: Option<GroupId>) -> Self {
        Self {
            anchor: ViewAnchor {
                group: self.anchor.group.or(around),
                ..self.anchor
            },
            ..self
        }
    }

    fn interior(&self) -> Transform {
        self.anchor.parent.then(self.local)
    }

    fn resting_interior(&self) -> Transform {
        self.anchor.resting.then(self.resting_local)
    }
}

pub(in crate::view) struct PaintingMove {
    pub moved: Transform,
    pub moved_at_rest: Transform,
    pub shift: Point,
}

pub(in crate::view) struct ComputedVisual {
    node: NodeId,
    inputs: VisualInputs,
    space: TransitionSpace,
    visual: Option<AnimatedVisual>,
}

struct SharedFrame {
    node: NodeId,
    inside: Transform,
    at_rest: Transform,
}

pub(in crate::view) struct Reprojected {
    pub moving: Moving,
    pub shared: Vec<SharedPresence>,
    pub presented: Vec<(GroupId, GroupSlots)>,
    pub moved: Transform,
    moved_at_rest: Transform,
    frames: Vec<SharedFrame>,
}

impl Reprojected {
    pub fn unmoved(moving: Moving, shared: Vec<SharedPresence>) -> Self {
        Self {
            moving,
            shared,
            presented: Vec::new(),
            moved: Transform::IDENTITY,
            moved_at_rest: Transform::IDENTITY,
            frames: Vec::new(),
        }
    }

    pub fn inside(&self, view: &View, node: NodeId) -> Transform {
        self.nearest(view, node, 0)
            .map_or(self.moved, |frame| frame.inside)
    }

    pub fn around(&self, view: &View, node: NodeId) -> Transform {
        self.nearest(view, node, 1)
            .map_or(self.moved_at_rest, |frame| frame.at_rest)
    }

    fn enclosing(&self, view: &View, node: NodeId) -> Transform {
        self.nearest(view, node, 1)
            .map_or(self.moved, |frame| frame.inside)
    }

    fn nearest(&self, view: &View, node: NodeId, skipped: usize) -> Option<&SharedFrame> {
        if self.frames.is_empty() {
            return None;
        }
        let index = index_of(&view.nodes, node)?;
        (view.parents.ancestry(index).skip(skipped)).find_map(|ancestor| {
            let id = view.nodes[ancestor].id;
            self.frames.iter().find(|frame| frame.node == id)
        })
    }
}

impl View {
    pub(super) fn open_shared_presence(
        &mut self,
        index: usize,
        anchor: ViewAnchor,
        inputs: &VisualInputs,
        animated: &AnimatedVisual,
        presence: PresenceSlots,
    ) -> OpenGroup {
        let id = self.nodes[index].id;
        let painted = if self.painting.canvas.flattened() {
            PaintedSlots::Flattened(presence.slots.clone())
        } else {
            PaintedSlots::Grouped
        };
        self.painting.shared.push(SharedPresence {
            node: id,
            composed_parent: self.nodes[inputs.composed_parent].id,
            target: inputs.target,
            playback: inputs.playback,
            painted,
            outline: self.parent_outline(index),
            look: PresentedLook::of(animated, presence.surfaces),
            anchor,
            local: presence.local,
            resting_local: presence.resting,
        });
        self.open_rebindable_group(GroupId::Presence(id), presence.slots, anchor.parent)
    }

    fn parent_outline(&self, index: usize) -> ParentOutline {
        let traced = self.is_island(index)
            && (self.parents.node_of(index)).is_some_and(|parent| {
                (self.nodes[parent].modifier.iter())
                    .any(|element| matches!(element, ModifierElement::MaterialGroup { .. }))
            });
        if traced {
            ParentOutline::Traced
        } else {
            ParentOutline::Untraced
        }
    }

    pub(super) fn shared_visual(
        &mut self,
        index: usize,
        inputs: &VisualInputs,
        space: &TransitionSpace,
    ) -> Option<AnimatedVisual> {
        let node = self.nodes[index].id;
        let computed = (self.painting.computed_shared.iter())
            .position(|computed| computed.node == node)
            .map(|position| self.painting.computed_shared.swap_remove(position));
        match computed {
            Some(computed) if computed.inputs == *inputs && computed.space == *space => {
                computed.visual
            }
            Some(_) | None => self.visual_followed_by_view(index, inputs, space),
        }
    }

    fn visual_followed_by_view(
        &mut self,
        index: usize,
        inputs: &VisualInputs,
        space: &TransitionSpace,
    ) -> Option<AnimatedVisual> {
        let scope = self.scope.clone();
        scope.track_further(Phase::Paint, || self.visual_of(index, inputs, space))
    }

    pub(super) fn visual_of(
        &mut self,
        index: usize,
        inputs: &VisualInputs,
        space: &TransitionSpace,
    ) -> Option<AnimatedVisual> {
        let relative = space.relative(inputs.target);
        self.visual(index, relative, inputs.playback, inputs.composed_parent)
    }

    pub(in crate::view) fn reproject_shared(
        &mut self,
        records: &[SharedPresence],
        groups: &[MovingGroup],
        painting_move: &PaintingMove,
    ) -> Option<Reprojected> {
        let mut moving = self.routing.moving.inside();
        moving.place(groups, painting_move.moved);
        let mut reprojected = Reprojected {
            moving,
            shared: Vec::with_capacity(records.len()),
            presented: Vec::new(),
            moved: painting_move.moved,
            moved_at_rest: painting_move.moved_at_rest,
            frames: Vec::new(),
        };
        let mut computed = Vec::new();
        for record in records {
            let shift = painting_move.shift;
            if !self.reproject(record, shift, &mut reprojected, &mut computed) {
                self.painting.computed_shared.append(&mut computed);
                return None;
            }
        }
        Some(reprojected)
    }

    fn reproject(
        &mut self,
        record: &SharedPresence,
        shift: Point,
        reprojected: &mut Reprojected,
        computed: &mut Vec<ComputedVisual>,
    ) -> bool {
        let (Some(index), Some(composed_parent)) = (
            index_of(&self.nodes, record.node),
            index_of(&self.nodes, record.composed_parent),
        ) else {
            return false;
        };
        let enclosing = reprojected.enclosing(self, record.node);
        let painted_parent = reprojected.moved.then(record.anchor.parent);
        let anchor = ViewAnchor {
            parent: enclosing.then(record.anchor.parent),
            group: record.anchor.group,
            resting: (reprojected.moving).at_rest_in(record.anchor.group, painted_parent),
            laid_out: record.anchor.laid_out.offset(shift.x, shift.y),
        };
        let inputs = VisualInputs {
            target: record.target,
            playback: record.playback,
            composed_parent,
        };
        let space = anchor.space(self.viewport_origin);
        let visual = self.visual_followed_by_view(index, &inputs, &space);
        let presented = (visual.as_ref()).map(|animated| {
            let presence = PresenceSlots::of(animated, record.target, &space);
            (PresentedLook::of(animated, presence.surfaces), presence)
        });
        computed.push(ComputedVisual {
            node: record.node,
            inputs,
            space,
            visual,
        });
        let Some((look, presence)) = presented else {
            return false;
        };
        if look != record.look
            || !record.painted.shows(&presence.slots)
            || !record.outline.holds(record.local, presence.local)
        {
            return false;
        }
        let id = GroupId::Presence(record.node);
        (reprojected.moving).rebind_group(id, &presence.slots.transform);
        let interior = anchor.parent.then(presence.local);
        let resting_interior = anchor.resting.then(presence.resting);
        reprojected.frames.push(SharedFrame {
            node: record.node,
            inside: interior.then(record.interior().inverse()),
            at_rest: resting_interior.then(record.resting_interior().inverse()),
        });
        if let PaintedSlots::Grouped = record.painted {
            (reprojected.presented).push((id, presence.slots));
        }
        reprojected.shared.push(SharedPresence {
            anchor,
            local: presence.local,
            resting_local: presence.resting,
            ..record.clone()
        });
        true
    }
}
