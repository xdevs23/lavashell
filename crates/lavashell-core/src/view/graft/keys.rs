// SPDX-License-Identifier: GPL-3.0-only
use crate::keyboard::{Key, Shortcut};
use crate::ui::NodeId;
use crate::view::InputEvent;

#[derive(Default)]
pub(in crate::view) struct ForwardedKeys(Vec<(Key, NodeId)>);

impl ForwardedKeys {
    pub fn press(&mut self, key: Key, graft: NodeId) {
        self.0.retain(|(pressed, _)| *pressed != key);
        self.0.push((key, graft));
    }

    pub fn release(&mut self, key: Key) -> Option<NodeId> {
        let position = self.0.iter().position(|(pressed, _)| *pressed == key)?;
        Some(self.0.remove(position).1)
    }

    pub fn forget_graft(&mut self, graft: NodeId) {
        self.0.retain(|(_, pressed_on)| *pressed_on != graft);
    }
}

impl InputEvent {
    pub(in crate::view) fn pressed_key(&self) -> Option<Key> {
        match self {
            Self::Key { key, .. } | Self::Shortcut(Shortcut { key, .. }) => Some(*key),
            _ => None,
        }
    }
}
