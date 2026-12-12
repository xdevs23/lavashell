// SPDX-License-Identifier: GPL-3.0-only
use super::Shown;
use super::diff::{NodeIdentity, diff_group_slots, mirrored_key};
use crate::scene::ChangeSink;
use crate::scene::tree::{
    ApplyError, Change, Group, GroupValues, NamespaceId, Node, SceneNodeId, SceneTree, Slot,
    SlotChange, TranslationAlignment,
};
use crate::view::FrameError;
use lavashell_ids::IdsExhausted;

impl Shown {
    pub(super) fn stand_in_for(&mut self, grafted: NamespaceId) -> Result<(), ApplyError> {
        if self.tree.holds_namespace(grafted) {
            return Ok(());
        }
        self.tree.create_namespace(grafted)?;
        self.stand_ins.extend([grafted]);
        Ok(())
    }

    pub(super) fn remove_ungrafted_stand_ins(&mut self) -> Result<(), ApplyError> {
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

    pub(super) fn update_group_slots<S: ChangeSink>(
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

    pub(super) fn scope_group<S: ChangeSink>(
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

    pub(super) fn group<S: ChangeSink>(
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

    pub(super) fn insert<S: ChangeSink>(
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

    pub(super) fn position<S: ChangeSink>(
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

    pub(super) fn id(&mut self, identity: NodeIdentity) -> Result<SceneNodeId, IdsExhausted> {
        if let Some(id) = self.ids.get(&identity) {
            return Ok(*id);
        }
        let id = SceneNodeId(self.scene_ids.next_id()?);
        self.ids.extend([(identity, id)]);
        self.identities.extend([(id, identity)]);
        Ok(id)
    }

    pub(super) fn forget(&mut self, id: SceneNodeId) -> Result<(), ApplyError> {
        let mut below = vec![id];
        while let Some(id) = below.pop() {
            if let Some(identity) = self.identities.remove(&id) {
                self.ids.retain(|kept, _| *kept != identity);
                if let NodeIdentity::Canvas { node, .. } = identity
                    && let Some(ids) = self.canvas_ids.get_mut(&node)
                {
                    ids.retain(|&kept| kept != id);
                    if ids.is_empty() {
                        self.canvas_ids.retain(|kept, _| *kept != node);
                    }
                }
            }
            self.items.retain(|&kept, _| kept != id);
            if self.tree.group(mirrored_key(id)).is_some() {
                below.extend_from_slice(self.tree.children(SceneTree::ROOT, Some(id))?);
            }
        }
        Ok(())
    }
}
