// SPDX-License-Identifier: GPL-3.0-only

mod actions;
mod ids;
mod mapping;
mod properties;
#[cfg(test)]
pub(crate) mod test_error;
#[cfg(test)]
mod tests;
mod text;

pub(crate) use ids::TreeOwner;

use lavashell_core::accessibility::{AccessibilityTree, ActionRequest};
use lavashell_core::scene::tree::NamespaceId;
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::NodeId;
use lavashell_core::view::GraftNode;
use lavashell_ids::IdsExhausted;
use lavashell_platform::AccessibilityRequest;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Republish {
    Always,
    WhenChanged,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GraftedTree {
    pub tree: AccessibilityTree,
    pub grafts: BTreeMap<NodeId, GraftNode>,
    pub focused_graft: Option<NamespaceId>,
}

pub(crate) struct GraftedAccessibility<'a> {
    pub host: &'a AccessibilityTree,
    pub host_grafts: BTreeMap<NodeId, GraftNode>,
    pub host_focused_graft: Option<NamespaceId>,
    pub guests: BTreeMap<NamespaceId, GraftedTree>,
}

impl GraftedAccessibility<'_> {
    fn tree(&self, owner: TreeOwner) -> Option<&AccessibilityTree> {
        match owner {
            TreeOwner::Host => Some(self.host),
            TreeOwner::Graft(namespace) => self.guests.get(&namespace).map(|guest| &guest.tree),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TargetedAction {
    pub owner: TreeOwner,
    pub request: ActionRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GuestSignature {
    pub revision: u64,
    pub grafts: BTreeMap<NodeId, GraftNode>,
    pub focused_graft: Option<NamespaceId>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PublishedSignature {
    pub host_revision: u64,
    pub host_grafts: BTreeMap<NodeId, GraftNode>,
    pub host_focused_graft: Option<NamespaceId>,
    pub guests: BTreeMap<NamespaceId, GuestSignature>,
}

#[derive(Default)]
enum Reading {
    #[default]
    Off,
    On(Option<PublishedSignature>),
}

#[derive(Default)]
pub(crate) struct SurfaceAccessibility {
    root_name: Option<String>,
    ids: ids::Ids,
    reading: Reading,
}

impl SurfaceAccessibility {
    pub(crate) fn new(root_name: Option<String>) -> Self {
        Self {
            root_name,
            ..Self::default()
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        matches!(self.reading, Reading::On(_))
    }

    pub(crate) fn activate(&mut self) {
        if let Reading::Off = self.reading {
            self.reading = Reading::On(None);
        }
    }

    pub(crate) fn deactivate(&mut self) {
        self.reading = Reading::Off;
    }

    pub(crate) fn publish_with<'a>(
        &mut self,
        surface: SurfaceId,
        signature: PublishedSignature,
        build: impl FnOnce() -> GraftedAccessibility<'a>,
        republish: Republish,
    ) -> Result<Option<AccessibilityRequest>, IdsExhausted> {
        let Reading::On(last) = &mut self.reading else {
            return Ok(None);
        };
        let published = last.as_ref() == Some(&signature);
        if republish == Republish::WhenChanged && published {
            return Ok(None);
        }
        let composed = build();
        if composed.host.nodes.is_empty() {
            return Ok(None);
        }
        let update = mapping::tree(&composed, &mut self.ids, self.root_name.as_deref())?;
        *last = Some(signature);
        Ok(Some(AccessibilityRequest::Publish {
            surface,
            tree: Box::new(update),
        }))
    }

    pub(crate) fn action(
        &self,
        request: accesskit::ActionRequest,
        composed: &GraftedAccessibility<'_>,
    ) -> Option<TargetedAction> {
        if let Reading::Off = self.reading {
            return None;
        }
        actions::request(request, composed, &self.ids)
    }
}
