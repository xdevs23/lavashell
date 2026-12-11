// SPDX-License-Identifier: GPL-3.0-only
use super::{GroupId, GroupSlots, Painted, PaintedLeaf};
use crate::retained::UnbalancedRestore;
use crate::scene::tree::{
    ApplyError, Change, Content, Group, GroupValues, NamespaceId, Node, NodeKey, Packet,
    SceneNodeId, SceneTree, SharedScope, Slot, SlotChange, TranslationAlignment,
};
use crate::scene::{Affine, ChangeSink, SinkId};
use crate::shape::RoundedRect;
use crate::ui::NodeId;
use crate::view::FrameError;
use lavashell_ids::{IdCounter, IdsExhausted};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum NodeIdentity {
    Group(GroupId),
    Graft(NamespaceId),
    Canvas {
        enclosing: Option<GroupId>,
        node: NodeId,
    },
    Leaf {
        enclosing: Option<GroupId>,
        index: usize,
    },
    Scope {
        enclosing: Option<GroupId>,
        index: usize,
    },
}

#[derive(Default)]
pub(in crate::view) struct Shown {
    sink: Option<SinkId>,
    tree: SceneTree,
    ids: HashMap<NodeIdentity, SceneNodeId>,
    identities: HashMap<SceneNodeId, NodeIdentity>,
    items: HashMap<SceneNodeId, Arc<[Painted]>>,
    scene_ids: IdCounter,
    stand_ins: BTreeSet<NamespaceId>,
    filled: Vec<(Option<SceneNodeId>, usize)>,
}

#[derive(Default)]
struct Counters {
    enclosing: Option<GroupId>,
    leaves: usize,
    scopes: usize,
}

impl Counters {
    fn within(enclosing: GroupId) -> Self {
        Self {
            enclosing: Some(enclosing),
            ..Self::default()
        }
    }

    fn leaf_identity(&mut self, painted: &PaintedLeaf) -> NodeIdentity {
        match painted {
            PaintedLeaf::Graft(namespace) => NodeIdentity::Graft(*namespace),
            PaintedLeaf::Canvas { node, .. } => NodeIdentity::Canvas {
                enclosing: self.enclosing,
                node: *node,
            },
            PaintedLeaf::Commands(_) | PaintedLeaf::Image(_) | PaintedLeaf::Stream(_) => {
                let index = self.leaves;
                self.leaves += 1;
                NodeIdentity::Leaf {
                    enclosing: self.enclosing,
                    index,
                }
            }
        }
    }

    fn scope_identity(&mut self) -> NodeIdentity {
        let index = self.scopes;
        self.scopes += 1;
        NodeIdentity::Scope {
            enclosing: self.enclosing,
            index,
        }
    }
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

    fn forget_scene(&mut self) {
        self.ids.clear();
        self.identities.clear();
        self.items.clear();
        self.stand_ins.clear();
        self.tree = SceneTree::default();
    }

    pub fn update<S: ChangeSink>(
        &mut self,
        items: &[Painted],
        followed: &BTreeMap<GroupId, Slot<Affine>>,
        presented: &[(GroupId, GroupSlots)],
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        (self.send_changes(items, followed, presented, sink))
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
        items: &[Painted],
        followed: &BTreeMap<GroupId, Slot<Affine>>,
        presented: &[(GroupId, GroupSlots)],
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        let mut filled = std::mem::take(&mut self.filled);
        filled.clear();
        let result = self.place_children(None, items, &mut Counters::default(), &mut filled, sink);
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
        self.remove_ungrafted_stand_ins()
            .map_err(FrameError::Mirror)?;
        self.send_followed(followed, sink)?;
        for (group, slots) in presented {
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
        filled: &mut Vec<(Option<SceneNodeId>, usize)>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        for (index, item) in items.iter().enumerate() {
            self.place(parent, index, item, counters, filled, sink)?;
        }
        filled.push((parent, items.len()));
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
        filled: &mut Vec<(Option<SceneNodeId>, usize)>,
        sink: &mut S,
    ) -> Result<(), FrameError<S::Error>> {
        match item {
            Painted::Leaf(painted) => {
                let identity = counters.leaf_identity(painted);
                let id = self.id(identity).map_err(FrameError::NumberSceneNode)?;
                let shown = self.tree.content(mirrored_key(id));
                let is_shown = shown.is_some();
                match replacement(painted, shown).map_err(FrameError::Packet)? {
                    None => self.position(id, parent, index, sink),
                    Some(content) if is_shown => {
                        self.change(Change::SetContent { id, content }, sink)?;
                        self.position(id, parent, index, sink)
                    }
                    Some(content) => self.insert(id, parent, index, Node::Leaf(content), sink),
                }
            }
            Painted::Scope { values, items } => {
                let id = self
                    .id(counters.scope_identity())
                    .map_err(FrameError::NumberSceneNode)?;
                self.scope_group(id, parent, index, values, sink)?;
                self.place_children(Some(id), items, counters, filled, sink)
            }
            Painted::Group {
                id: group_id,
                group,
                items,
            } => {
                let id = (self.id(NodeIdentity::Group(*group_id)))
                    .map_err(FrameError::NumberSceneNode)?;
                self.group(id, parent, index, group, sink)?;
                let shown = self.items.get(&id);
                if shown.is_some_and(|shown| Arc::ptr_eq(shown, items)) {
                    return Ok(());
                }
                let _items_shown_before = self.items.insert(id, items.clone());
                let mut counters = Counters::within(*group_id);
                self.place_children(Some(id), items, &mut counters, filled, sink)
            }
        }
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
            }
            let _items_of_a_forgotten_node = self.items.remove(&id);
            if self.tree.group(mirrored_key(id)).is_some() {
                below.extend_from_slice(self.tree.children(SceneTree::ROOT, Some(id))?);
            }
        }
        Ok(())
    }
}

fn replacement(
    painted: &PaintedLeaf,
    shown: Option<&Content>,
) -> Result<Option<Content>, UnbalancedRestore> {
    let unchanged = match (painted, shown) {
        (
            PaintedLeaf::Commands(commands) | PaintedLeaf::Canvas { commands, .. },
            Some(Content::Packet(shown)),
        ) => Arc::ptr_eq(shown.commands(), commands) || shown.commands()[..] == commands[..],
        (PaintedLeaf::Image(image), Some(Content::Image(shown))) => shown.shows_same(image),
        (PaintedLeaf::Stream(stream), Some(Content::Stream(shown))) => shown.shows_same(stream),
        (PaintedLeaf::Graft(namespace), Some(Content::Graft(shown))) => namespace == shown,
        _ => false,
    };
    if unchanged {
        return Ok(None);
    }
    let content = match painted {
        PaintedLeaf::Commands(commands) | PaintedLeaf::Canvas { commands, .. } => {
            Content::Packet(Packet::new(commands.clone())?)
        }
        PaintedLeaf::Image(image) => Content::Image(image.clone()),
        PaintedLeaf::Stream(stream) => Content::Stream(stream.clone()),
        PaintedLeaf::Graft(namespace) => Content::Graft(*namespace),
    };
    Ok(Some(content))
}

fn diff_group_slots(
    shown: &Group,
    transform: &Slot<Affine>,
    opacity: &Slot<f64>,
    clip: Option<&Slot<RoundedRect>>,
    scope: Option<&SharedScope>,
    translation_alignment: TranslationAlignment,
) -> Vec<SlotChange> {
    let mut slots = Vec::new();
    if shown.transform != *transform {
        slots.push(SlotChange::Transform(transform.clone()));
    }
    if shown.opacity != *opacity {
        slots.push(SlotChange::Opacity(opacity.clone()));
    }
    if shown.clip.as_ref() != clip {
        slots.push(SlotChange::Clip(clip.cloned()));
    }
    if shown.scope.as_ref() != scope {
        slots.push(SlotChange::Scope(scope.cloned()));
    }
    if shown.translation_alignment != translation_alignment {
        slots.push(SlotChange::TranslationAlignment(translation_alignment));
    }
    slots
}

fn mirrored_key(id: SceneNodeId) -> NodeKey {
    NodeKey::new(SceneTree::ROOT, id)
}
