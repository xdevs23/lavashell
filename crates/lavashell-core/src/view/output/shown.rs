// SPDX-License-Identifier: GPL-3.0-only
mod diff;
#[cfg(test)]
mod tests;

pub(in crate::view) use diff::ShownFrame;

use super::{GroupId, Painted, PaintedLeaf};
use crate::scene::tree::{
    ApplyError, Change, Content, Group, GroupValues, NamespaceId, Node, Packet, SceneNodeId,
    SceneTree, Slot, SlotChange, TranslationAlignment,
};
use crate::scene::{Affine, ChangeSink, SinkId};
use crate::ui::NodeId;
use crate::view::FrameError;
use crate::view::retained::RetainedCanvases;
use diff::{
    Counters, GroupPlacement, NodeIdentity, PlaceContext, PlacedItem, diff_group_slots,
    mirrored_key, replacement,
};
use lavashell_ids::{IdCounter, IdsExhausted};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Default)]
pub(in crate::view) struct Shown {
    sink: Option<SinkId>,
    tree: SceneTree,
    ids: HashMap<NodeIdentity, SceneNodeId>,
    identities: HashMap<SceneNodeId, NodeIdentity>,
    canvas_ids: HashMap<NodeId, SceneNodeId>,
    items: HashMap<SceneNodeId, Arc<[Painted]>>,
    scene_ids: IdCounter,
    stand_ins: BTreeSet<NamespaceId>,
    filled: Vec<(Option<SceneNodeId>, usize)>,
}

impl Shown {
    pub fn is_shown_to(&self, sink: SinkId) -> bool {
        self.sink == Some(sink)
    }

    pub fn retarget(&mut self, sink: Option<SinkId>) {
        if self.sink != sink {
            self.sink = sink;
            self.forget_scene();
        }
    }

    pub fn has_canvas(&self, node: NodeId) -> bool {
        self.canvas_ids.contains_key(&node)
    }

    fn forget_scene(&mut self) {
        self.ids.clear();
        self.identities.clear();
        self.canvas_ids.clear();
        self.items.clear();
        self.stand_ins.clear();
        self.tree = SceneTree::default();
    }

    pub fn update<S: ChangeSink>(
        &mut self,
        frame: ShownFrame<'_>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        (self.send_changes(frame, sink))
            .and_then(|()| sink.end_frame().map_err(FrameError::Sink))
            .inspect_err(|_| self.forget_scene())
    }

    pub fn update_canvases<S: ChangeSink>(
        &mut self,
        dirty: &[NodeId],
        canvases: &RetainedCanvases,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        self.apply_dirty_canvases(dirty, canvases, sink)
            .and_then(|()| sink.end_frame().map_err(FrameError::Sink))
            .inspect_err(|_| self.forget_scene())
    }

    pub fn update_slots<S: ChangeSink>(
        &mut self,
        followed: &BTreeMap<GroupId, Slot<Affine>>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        (self.send_followed(followed, sink))
            .and_then(|()| sink.end_frame().map_err(FrameError::Sink))
            .inspect_err(|_| self.forget_scene())
    }

    fn send_changes<S: ChangeSink>(
        &mut self,
        frame: ShownFrame<'_>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let mut filled = std::mem::take(&mut self.filled);
        filled.clear();
        let mut place = PlaceContext {
            component_slots: frame.component_slots,
            canvases: frame.canvases,
            filled: &mut filled,
            sink,
        };
        let result = self
            .place_children(None, frame.items, &mut Counters::default(), &mut place)
            .and_then(|()| self.update_component_slots(&mut place));
        if let Err(error) = result {
            self.filled = filled;
            return Err(error);
        }
        for &(parent, placed) in &filled {
            if let Err(error) = self.remove_unplaced(parent, placed, sink) {
                self.filled = filled;
                return Err(error);
            }
        }
        self.filled = filled;
        self.apply_dirty_canvases(frame.dirty_canvases, frame.canvases, sink)?;
        self.remove_ungrafted_stand_ins()
            .map_err(FrameError::Mirror)?;
        self.send_followed(frame.followed, sink)?;
        for (group, slots) in frame.presented {
            self.set_slots(*group, sink, |shown| {
                let transform = (shown.transform != slots.transform)
                    .then(|| SlotChange::Transform(slots.transform.clone()));
                let opacity = (shown.opacity != slots.opacity)
                    .then(|| SlotChange::Opacity(slots.opacity.clone()));
                transform.into_iter().chain(opacity).collect()
            })?;
        }
        Ok(())
    }

    fn apply_dirty_canvases<S: ChangeSink>(
        &mut self,
        dirty: &[NodeId],
        canvases: &RetainedCanvases,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        for &node in dirty {
            let Some(&id) = self.canvas_ids.get(&node) else {
                continue;
            };
            let Some(commands) = canvases.commands(node) else {
                continue;
            };
            let unchanged = matches!(
                self.tree.content(mirrored_key(id)),
                Some(Content::Packet(shown))
                    if Arc::ptr_eq(shown.commands(), commands)
                        || shown.commands()[..] == commands[..]
            );
            if !unchanged {
                let packet = Packet::new(commands.clone()).map_err(FrameError::Packet)?;
                self.change(
                    Change::SetContent {
                        id,
                        content: Content::Packet(packet),
                    },
                    sink,
                )?;
            }
        }
        Ok(())
    }

    fn send_followed<S: ChangeSink>(
        &mut self,
        followed: &BTreeMap<GroupId, Slot<Affine>>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        for (group, transform) in followed {
            self.set_slots(*group, sink, |shown| {
                (shown.transform != *transform)
                    .then(|| SlotChange::Transform(transform.clone()))
                    .into_iter()
                    .collect()
            })?;
        }
        Ok(())
    }

    fn set_slots<S: ChangeSink>(
        &mut self,
        group: GroupId,
        sink: &mut S,
        changed: impl FnOnce(&Group) -> Vec<SlotChange>,
    ) -> Result<(), FrameError<S::Error>> {
        let Some(&id) = self.ids.get(&NodeIdentity::Group(group)) else {
            return Ok(());
        };
        let slots = self.tree.group(mirrored_key(id)).map(changed);
        for slot in slots.into_iter().flatten() {
            self.change(Change::SetSlot { id, slot }, sink)?;
        }
        Ok(())
    }

    fn change<S: ChangeSink>(
        &mut self,
        change: Change,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        if let Some(grafted) = change.grafted_namespace() {
            self.stand_in_for(grafted).map_err(FrameError::Mirror)?;
        }
        (self.tree.apply_change(SceneTree::ROOT, change.clone())).map_err(FrameError::Mirror)?;
        sink.change(change).map_err(FrameError::Sink)
    }

    fn stand_in_for(&mut self, grafted: NamespaceId) -> Result<(), ApplyError> {
        if self.tree.holds_namespace(grafted) {
            return Ok(());
        }
        self.tree.create_namespace(grafted)?;
        self.stand_ins.extend([grafted]);
        Ok(())
    }

    fn remove_ungrafted_stand_ins(&mut self) -> Result<(), ApplyError> {
        if self.stand_ins.is_empty() {
            return Ok(());
        }
        let ungrafted: Vec<_> = (self.stand_ins.iter().copied())
            .filter(|stand_in| !self.tree.is_grafted(*stand_in))
            .collect();
        for stand_in in ungrafted {
            self.tree.remove_namespace(stand_in)?;
            self.stand_ins.retain(|kept| *kept != stand_in);
        }
        Ok(())
    }

    fn place_children<S: ChangeSink>(
        &mut self,
        parent: Option<SceneNodeId>,
        items: &[Painted],
        counters: &mut Counters,
        place: &mut PlaceContext<'_, S>,
    ) -> Result<(), FrameError<S::Error>> {
        let mut placed = 0;
        for item in items {
            if matches!(
                self.place(parent, placed, item, counters, place)?,
                PlacedItem::Placed
            ) {
                placed += 1;
            }
        }
        place.filled.push((parent, placed));
        Ok(())
    }

    fn update_component_slots<S: ChangeSink>(
        &mut self,
        place: &mut PlaceContext<'_, S>,
    ) -> Result<(), FrameError<S::Error>> {
        for &child in place.component_slots.order() {
            let Some(placed) = place.component_slots.get(child) else {
                continue;
            };
            let group_id = GroupId::Component(child);
            let Some(&id) = self.ids.get(&NodeIdentity::Group(group_id)) else {
                continue;
            };
            self.update_group_slots(id, &placed.group, place.sink)?;
            if self
                .items
                .get(&id)
                .is_some_and(|shown| Arc::ptr_eq(shown, &placed.items))
            {
                continue;
            }
            let _items_shown_before = self.items.insert(id, placed.items.clone());
            let mut counters = Counters::within(group_id);
            self.place_children(Some(id), &placed.items, &mut counters, place)?;
        }
        Ok(())
    }

    fn remove_unplaced<S: ChangeSink>(
        &mut self,
        parent: Option<SceneNodeId>,
        placed: usize,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let children = (self.tree.children(SceneTree::ROOT, parent)).map_err(FrameError::Mirror)?;
        if children.len() <= placed {
            return Ok(());
        }
        let leftovers = children[placed..].to_vec();
        for id in leftovers {
            self.forget(id).map_err(FrameError::Mirror)?;
            self.change(Change::Remove { id }, sink)?;
        }
        Ok(())
    }

    fn place<S: ChangeSink>(
        &mut self,
        parent: Option<SceneNodeId>,
        index: usize,
        item: &Painted,
        counters: &mut Counters,
        place: &mut PlaceContext<'_, S>,
    ) -> Result<PlacedItem, FrameError<S::Error>> {
        match item {
            Painted::Leaf(painted) => {
                let identity = counters.leaf_identity(painted);
                let id = self.id(identity).map_err(FrameError::NumberSceneNode)?;
                if let PaintedLeaf::Canvas { node, .. } = painted {
                    let _previous_scene_id_of_moved_canvas = self.canvas_ids.insert(*node, id);
                }
                let shown = self.tree.content(mirrored_key(id));
                let is_shown = shown.is_some();
                match replacement(painted, shown, place.canvases).map_err(FrameError::Packet)? {
                    None => self.position(id, parent, index, place.sink)?,
                    Some(content) if is_shown => {
                        self.change(Change::SetContent { id, content }, place.sink)?;
                        self.position(id, parent, index, place.sink)?;
                    }
                    Some(content) => {
                        self.insert(id, parent, index, Node::Leaf(content), place.sink)?;
                    }
                }
                Ok(PlacedItem::Placed)
            }
            Painted::Scope { values, items } => {
                let id = self
                    .id(counters.scope_identity())
                    .map_err(FrameError::NumberSceneNode)?;
                self.scope_group(id, parent, index, values, place.sink)?;
                self.place_children(Some(id), items, counters, place)?;
                Ok(PlacedItem::Placed)
            }
            Painted::Group {
                id: group_id,
                group,
                items,
            } => {
                let target = GroupPlacement {
                    parent,
                    index,
                    group_id: *group_id,
                    group,
                    items,
                };
                self.place_group(target, place)?;
                Ok(PlacedItem::Placed)
            }
            Painted::ComponentSlot(child) => {
                let Some(placed) = place.component_slots.get(*child) else {
                    return Ok(PlacedItem::Empty);
                };
                let target = GroupPlacement {
                    parent,
                    index,
                    group_id: GroupId::Component(*child),
                    group: &placed.group,
                    items: &placed.items,
                };
                self.place_group(target, place)?;
                Ok(PlacedItem::Placed)
            }
        }
    }

    fn place_group<S: ChangeSink>(
        &mut self,
        target: GroupPlacement<'_>,
        place: &mut PlaceContext<'_, S>,
    ) -> Result<(), FrameError<S::Error>> {
        let id =
            (self.id(NodeIdentity::Group(target.group_id))).map_err(FrameError::NumberSceneNode)?;
        self.group(id, target.parent, target.index, target.group, place.sink)?;
        if self
            .items
            .get(&id)
            .is_some_and(|shown| Arc::ptr_eq(shown, target.items))
        {
            return Ok(());
        }
        let _items_shown_before = self.items.insert(id, target.items.clone());
        let mut counters = Counters::within(target.group_id);
        self.place_children(Some(id), target.items, &mut counters, place)
    }

    fn update_group_slots<S: ChangeSink>(
        &mut self,
        id: SceneNodeId,
        group: &Group,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let Some(shown) = self.tree.group(mirrored_key(id)) else {
            return Ok(());
        };
        let slots = diff_group_slots(
            shown,
            &group.transform,
            &group.opacity,
            group.clip.as_ref(),
            group.scope.as_ref(),
            group.translation_alignment,
        );
        for slot in slots {
            self.change(Change::SetSlot { id, slot }, sink)?;
        }
        Ok(())
    }

    fn scope_group<S: ChangeSink>(
        &mut self,
        id: SceneNodeId,
        parent: Option<SceneNodeId>,
        index: usize,
        values: &GroupValues,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        self.update_group(
            id,
            parent,
            index,
            || values.clone().into(),
            |shown| {
                let transform = Slot::Value(values.transform);
                let opacity = Slot::Value(values.opacity);
                let clip = values.clip.map(Slot::Value);
                diff_group_slots(
                    shown,
                    &transform,
                    &opacity,
                    clip.as_ref(),
                    values.scope.as_ref(),
                    TranslationAlignment::Exact,
                )
            },
            sink,
        )
    }

    fn group<S: ChangeSink>(
        &mut self,
        id: SceneNodeId,
        parent: Option<SceneNodeId>,
        index: usize,
        group: &Group,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        self.update_group(
            id,
            parent,
            index,
            || group.clone(),
            |shown| {
                diff_group_slots(
                    shown,
                    &group.transform,
                    &group.opacity,
                    group.clip.as_ref(),
                    group.scope.as_ref(),
                    group.translation_alignment,
                )
            },
            sink,
        )
    }

    fn update_group<S: ChangeSink>(
        &mut self,
        id: SceneNodeId,
        parent: Option<SceneNodeId>,
        index: usize,
        build: impl FnOnce() -> Group,
        diff: impl FnOnce(&Group) -> Vec<SlotChange>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let Some(shown) = self.tree.group(mirrored_key(id)) else {
            return self.insert(id, parent, index, Node::Group(build()), sink);
        };
        for slot in diff(shown) {
            self.change(Change::SetSlot { id, slot }, sink)?;
        }
        self.position(id, parent, index, sink)
    }

    fn insert<S: ChangeSink>(
        &mut self,
        id: SceneNodeId,
        parent: Option<SceneNodeId>,
        index: usize,
        node: Node,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let insert = Change::Insert {
            id,
            parent,
            index: u32::try_from(index).map_err(FrameError::ChildIndex)?,
            node,
        };
        self.change(insert, sink)
    }

    fn position<S: ChangeSink>(
        &mut self,
        id: SceneNodeId,
        parent: Option<SceneNodeId>,
        index: usize,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let children = (self.tree.children(SceneTree::ROOT, parent)).map_err(FrameError::Mirror)?;
        if children.get(index) == Some(&id) {
            return Ok(());
        }
        let index = u32::try_from(index).map_err(FrameError::ChildIndex)?;
        self.change(Change::Move { id, parent, index }, sink)
    }

    fn id(&mut self, identity: NodeIdentity) -> Result<SceneNodeId, IdsExhausted> {
        if let Some(id) = self.ids.get(&identity) {
            return Ok(*id);
        }
        let id = SceneNodeId(self.scene_ids.next_id()?);
        let _none_for_a_new_identity = self.ids.insert(identity, id);
        let _none_for_a_new_id = self.identities.insert(id, identity);
        Ok(id)
    }

    fn forget(&mut self, id: SceneNodeId) -> Result<(), ApplyError> {
        let mut below = vec![id];
        while let Some(id) = below.pop() {
            if let Some(identity) = self.identities.remove(&id) {
                let _id_of_a_forgotten_node = self.ids.remove(&identity);
                if let NodeIdentity::Canvas { node, .. } = identity
                    && self.canvas_ids.get(&node) == Some(&id)
                {
                    let _forgotten_canvas = self.canvas_ids.remove(&node);
                }
            }
            let _items_of_a_forgotten_node = self.items.remove(&id);
            if self.tree.group(mirrored_key(id)).is_some() {
                below.extend_from_slice(self.tree.children(SceneTree::ROOT, Some(id))?);
            }
        }
        Ok(())
    }
}
