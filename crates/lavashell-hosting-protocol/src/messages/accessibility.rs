// SPDX-License-Identifier: GPL-3.0-only

use crate::{GuestList, StreamedList, UpdateBase};
use lavashell_core::accessibility::{AccessibleNode, ActionRequest};
use lavashell_core::ui::NodeId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AccessibilityControl {
    Activate,
    Deactivate,
    Action(ActionRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AccessibilityRevision(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessibilityHead {
    pub revision: AccessibilityRevision,
    pub base: UpdateBase<AccessibilityRevision>,
    pub root: NodeId,
    pub focus: Option<NodeId>,
}

impl StreamedList for AccessibilityHead {
    type Revision = AccessibilityRevision;
    type Element = AccessibilityChange;

    const LIST: GuestList = GuestList::Accessibility;

    fn revision(&self) -> AccessibilityRevision {
        self.revision
    }

    fn base(&self) -> UpdateBase<AccessibilityRevision> {
        self.base
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AccessibilityChange {
    Set(Box<AccessibleNode>),
    Remove(NodeId),
}
