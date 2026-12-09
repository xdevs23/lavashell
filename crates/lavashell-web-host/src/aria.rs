// SPDX-License-Identifier: GPL-3.0-only
use accesskit::{Action, ActionData, ActionRequest, NodeId, TreeId, TreeUpdate};
use accesskit_consumer::{NodeRef, Tree, TreeChangeHandler};
use lavashell_core::geometry::Rect;
use properties::{AriaProperties, ReadNode};
use property_sources::PropertySources;
use std::collections::{BTreeMap, BTreeSet};

mod mirror_plan;
mod properties;
mod property_sources;
mod role;

pub use accesskit::NodeId as AriaNodeId;
pub use mirror_plan::{
    AriaChildPlacement, AriaIdScope, aria_bool, aria_number, plan_child_placement,
};
pub use properties::ValueRange;

#[derive(Clone, Debug, PartialEq)]
pub enum AriaMutation {
    CreateElement(NodeId),
    RemoveElement(NodeId),
    SetRoot(NodeId),
    SetParentAndOrder {
        node: NodeId,
        parent: NodeId,
        index: usize,
    },
    SetRole {
        node: NodeId,
        role: Option<&'static str>,
    },
    SetLabel {
        node: NodeId,
        label: Option<String>,
    },
    SetText {
        node: NodeId,
        text: Option<String>,
    },
    SetRoleDescription {
        node: NodeId,
        role_description: Option<String>,
    },
    SetDescription {
        node: NodeId,
        description: Option<String>,
    },
    SetDescribedBy {
        node: NodeId,
        described_by: Vec<NodeId>,
    },
    SetControls {
        node: NodeId,
        controls: Vec<NodeId>,
    },
    SetPositionInSet {
        node: NodeId,
        position_in_set: Option<usize>,
    },
    SetSizeOfSet {
        node: NodeId,
        size_of_set: Option<usize>,
    },
    SetLevel {
        node: NodeId,
        level: Option<usize>,
    },
    SetValueText {
        node: NodeId,
        value_text: Option<String>,
    },
    SetValueRange {
        node: NodeId,
        value_range: Option<ValueRange>,
    },
    SetChecked {
        node: NodeId,
        checked: Option<&'static str>,
    },
    SetExpanded {
        node: NodeId,
        expanded: Option<bool>,
    },
    SetSelected {
        node: NodeId,
        selected: Option<bool>,
    },
    SetDisabled {
        node: NodeId,
        disabled: bool,
    },
    SetReadOnly {
        node: NodeId,
        read_only: bool,
    },
    SetRequired {
        node: NodeId,
        required: bool,
    },
    SetInvalid {
        node: NodeId,
        invalid: Option<&'static str>,
    },
    SetBusy {
        node: NodeId,
        busy: bool,
    },
    SetModal {
        node: NodeId,
        modal: bool,
    },
    SetLiveRegion {
        node: NodeId,
        live: Option<&'static str>,
    },
    SetBoundsCss {
        node: NodeId,
        bounds: Option<Rect>,
    },
    SetFocus(Option<NodeId>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AriaAction {
    pub node: NodeId,
    pub kind: AriaActionKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AriaActionKind {
    Focus,
    Click,
    Increment,
    Decrement,
    SetValue(String),
    SetNumericValue(f64),
}

#[derive(Default)]
pub(crate) struct AriaMirror {
    tree: Option<Tree>,
    window_focused: bool,
    shown: BTreeMap<NodeId, ShownElement>,
    property_sources: PropertySources,
    root: Option<NodeId>,
    focus: Option<NodeId>,
}

#[derive(Default)]
struct ShownElement {
    properties: AriaProperties,
    children: Vec<NodeId>,
}

#[derive(Default)]
struct ChangedNodes {
    touched: BTreeSet<NodeId>,
    removed: BTreeSet<NodeId>,
}

impl TreeChangeHandler for ChangedNodes {
    fn node_added(&mut self, node: &NodeRef<'_>) {
        self.touched.extend([node_id(node)]);
    }

    fn node_updated(&mut self, _: &NodeRef<'_>, new_node: &NodeRef<'_>) {
        self.touched.extend([node_id(new_node)]);
    }

    fn focus_moved(&mut self, _: Option<&NodeRef<'_>>, _: Option<&NodeRef<'_>>) {}

    fn node_removed(&mut self, node: &NodeRef<'_>) {
        self.removed.extend([node_id(node)]);
    }
}

impl AriaMirror {
    pub(crate) fn publish(&mut self, update: TreeUpdate) -> Vec<AriaMutation> {
        if update.tree_id != TreeId::ROOT {
            return Vec::new();
        }
        let mut changed = ChangedNodes::default();
        match &mut self.tree {
            Some(tree) => tree.update_and_process_changes(update, &mut changed),
            None if update.tree.is_some() => {
                let tree = Tree::new(update, self.window_focused);
                changed.touched = all_nodes(tree.state().root());
                self.tree = Some(tree);
            }
            None => return Vec::new(),
        }
        self.mirror(&changed)
    }

    pub(crate) fn change_window_focus(&mut self, focused: bool) -> Vec<AriaMutation> {
        self.window_focused = focused;
        let mut changed = ChangedNodes::default();
        let Some(tree) = &mut self.tree else {
            return Vec::new();
        };
        tree.update_host_focus_state_and_process_changes(focused, &mut changed);
        self.mirror(&changed)
    }

    pub(crate) fn clear(&mut self) -> Vec<AriaMutation> {
        self.tree = None;
        self.root = None;
        self.focus = None;
        self.property_sources = PropertySources::default();
        std::mem::take(&mut self.shown)
            .into_keys()
            .map(AriaMutation::RemoveElement)
            .collect()
    }

    pub(crate) fn action_request(&self, action: AriaAction) -> Option<ActionRequest> {
        if !self.shown.contains_key(&action.node) {
            return None;
        }
        let (action_kind, data) = match action.kind {
            AriaActionKind::Focus => (Action::Focus, None),
            AriaActionKind::Click => (Action::Click, None),
            AriaActionKind::Increment => (Action::Increment, None),
            AriaActionKind::Decrement => (Action::Decrement, None),
            AriaActionKind::SetValue(value) => {
                (Action::SetValue, Some(ActionData::Value(value.into())))
            }
            AriaActionKind::SetNumericValue(value) => {
                (Action::SetValue, Some(ActionData::NumericValue(value)))
            }
        };
        Some(ActionRequest {
            action: action_kind,
            target_tree: TreeId::ROOT,
            target_node: action.node,
            data,
        })
    }

    fn mirror(&mut self, changed: &ChangedNodes) -> Vec<AriaMutation> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let state = tree.state();
        let rederived = self.property_sources.readers_of(&changed.touched);
        let mut mutations: Vec<AriaMutation> = (changed.removed.iter())
            .filter(|node| self.shown.remove(node).is_some())
            .map(|node| AriaMutation::RemoveElement(*node))
            .collect();
        for removed in &changed.removed {
            self.property_sources.forget(*removed);
        }
        let refreshed: BTreeSet<NodeId> = (changed.touched.iter())
            .chain(rederived.difference(&changed.removed))
            .copied()
            .collect();
        let refreshed: Vec<NodeRef<'_>> = (refreshed.into_iter())
            .filter_map(|node| state.node_by_tree_local_id(node, TreeId::ROOT))
            .collect();
        for node in &refreshed {
            let id = node_id(node);
            let earlier = self.shown.get(&id);
            if earlier.is_none() {
                mutations.push(AriaMutation::CreateElement(id));
            }
            let ReadNode {
                properties,
                sources,
            } = AriaProperties::read(node);
            let unset = AriaProperties::default();
            let earlier_properties = earlier.map_or(&unset, |element| &element.properties);
            mutations.extend(properties.changes_from(earlier_properties, id));
            self.shown.entry(id).or_default().properties = properties;
            self.property_sources.change(id, sources);
        }
        let touched: Vec<&NodeRef<'_>> = (refreshed.iter())
            .filter(|node| changed.touched.contains(&node_id(node)))
            .collect();
        let root = node_id(&state.root());
        if self.root.replace(root) != Some(root) {
            mutations.push(AriaMutation::SetRoot(root));
        }
        for node in touched {
            let parent = node_id(node);
            let children: Vec<NodeId> = node.children().map(|child| node_id(&child)).collect();
            let element = self.shown.entry(parent).or_default();
            if element.children != children {
                mutations.extend(children.iter().enumerate().map(|(index, child)| {
                    AriaMutation::SetParentAndOrder {
                        node: *child,
                        parent,
                        index,
                    }
                }));
                element.children = children;
            }
        }
        let focus = state.focus().map(|focused| node_id(&focused));
        if self.focus != focus {
            self.focus = focus;
            mutations.push(AriaMutation::SetFocus(focus));
        }
        mutations
    }
}

fn node_id(node: &NodeRef<'_>) -> NodeId {
    node.locate().0
}

fn all_nodes(root: NodeRef<'_>) -> BTreeSet<NodeId> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![root];
    while let Some(node) = waiting.pop() {
        found.extend([node_id(&node)]);
        waiting.extend(node.children());
    }
    found
}

#[cfg(test)]
mod tests;
