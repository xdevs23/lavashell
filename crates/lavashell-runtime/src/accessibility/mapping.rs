// SPDX-License-Identifier: GPL-3.0-only
use super::ids::{Ids, TreeOwner};
use super::{GraftedAccessibility, GraftedTree, properties, text};
use accesskit::{Node, NodeId as NativeId, Rect, Role as NativeRole, TreeId, TreeInfo, TreeUpdate};
use lavashell_core::accessibility::{AccessibilityTree, AccessibleNode, ActionKind, Role};
use lavashell_core::prelude::{Axis, Dp, NodeId, Rect as CoreRect};
use lavashell_core::scene::tree::NamespaceId;
use lavashell_core::view::GraftNode;
use lavashell_ids::IdsExhausted;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(super) struct Placement {
    offset_x: Dp,
    offset_y: Dp,
    scale_x: f64,
    scale_y: f64,
    clip: Option<CoreRect>,
}

impl Placement {
    pub(super) const IDENTITY: Self = Self {
        offset_x: Dp::ZERO,
        offset_y: Dp::ZERO,
        scale_x: 1.0,
        scale_y: 1.0,
        clip: None,
    };

    pub(super) fn translate(self, rect: CoreRect) -> CoreRect {
        CoreRect::new(
            Dp::new(rect.x.get() * self.scale_x) + self.offset_x,
            Dp::new(rect.y.get() * self.scale_y) + self.offset_y,
            Dp::new(rect.width.get() * self.scale_x),
            Dp::new(rect.height.get() * self.scale_y),
        )
    }

    pub(super) fn clip_rect(self, translated: CoreRect) -> CoreRect {
        match self.clip {
            Some(clip) => translated
                .intersection(clip)
                .unwrap_or_else(|| CoreRect::new(translated.x, translated.y, Dp::ZERO, Dp::ZERO)),
            None => translated,
        }
    }

    pub(super) fn bounds(self, rect: CoreRect) -> CoreRect {
        self.clip_rect(self.translate(rect))
    }

    fn nested(
        self,
        graft_bounds: CoreRect,
        graft_visible: Option<CoreRect>,
        graft_scale_x: f64,
        graft_scale_y: f64,
    ) -> Self {
        let translated_bounds = self.translate(graft_bounds);
        let host_box = match graft_visible {
            Some(visible) => self.translate(visible),
            None => CoreRect::new(translated_bounds.x, translated_bounds.y, Dp::ZERO, Dp::ZERO),
        };
        let clip = match self.clip {
            Some(existing) => existing.intersection(host_box).or(Some(CoreRect::new(
                host_box.x,
                host_box.y,
                Dp::ZERO,
                Dp::ZERO,
            ))),
            None => Some(host_box),
        };
        Self {
            offset_x: translated_bounds.x,
            offset_y: translated_bounds.y,
            scale_x: self.scale_x * graft_scale_x,
            scale_y: self.scale_y * graft_scale_y,
            clip,
        }
    }
}

pub(super) fn tree(
    composed: &GraftedAccessibility<'_>,
    ids: &mut Ids,
    root_name: Option<&str>,
) -> Result<TreeUpdate, IdsExhausted> {
    let root = ids.node(TreeOwner::Host, composed.host.root)?;
    let mut builder = TreeBuilder {
        guests: &composed.guests,
        root_name,
        ids,
        nodes: Vec::new(),
        visited: BTreeSet::new(),
    };
    builder.emit_tree(
        TreeOwner::Host,
        composed.host,
        &composed.host_grafts,
        Placement::IDENTITY,
    )?;
    let emitted_grafts = builder.visited;
    let nodes = builder.nodes;
    let emitted_nodes: BTreeSet<NativeId> = nodes.iter().map(|(id, _)| *id).collect();
    ids.retain(&emitted_nodes);
    let mut info = TreeInfo::new(root);
    info.toolkit_name = Some("Lavashell".into());
    info.toolkit_version = Some(env!("CARGO_PKG_VERSION").into());
    let focus = resolve_focus(composed, &emitted_grafts, &emitted_nodes, ids, root)?;
    Ok(TreeUpdate {
        nodes,
        tree: Some(info),
        tree_id: TreeId::ROOT,
        focus,
    })
}

struct TreeBuilder<'a> {
    guests: &'a BTreeMap<NamespaceId, GraftedTree>,
    root_name: Option<&'a str>,
    ids: &'a mut Ids,
    nodes: Vec<(NativeId, Node)>,
    visited: BTreeSet<NamespaceId>,
}

impl TreeBuilder<'_> {
    fn emit_tree(
        &mut self,
        owner: TreeOwner,
        tree: &AccessibilityTree,
        grafts: &BTreeMap<NodeId, GraftNode>,
        placement: Placement,
    ) -> Result<(), IdsExhausted> {
        let parents: BTreeMap<_, _> = tree
            .nodes
            .values()
            .flat_map(|node| node.children.iter().map(move |child| (*child, node.id)))
            .collect();
        let mut nested_grafts = Vec::new();
        for source in tree.nodes.values() {
            let mut scoped = self.ids.scoped(owner);
            let id = scoped.node(source.id)?;
            let mut node = Node::new(role(&source.role));
            let mut children = scoped.nodes(&source.children)?;
            if let Some(&graft) = grafts.get(&source.id)
                && let Some(guest) = self.guests.get(&graft.namespace)
                && guest.tree.nodes.contains_key(&guest.tree.root)
                && self.visited.insert(graft.namespace)
            {
                let guest_root = self
                    .ids
                    .node(TreeOwner::Graft(graft.namespace), guest.tree.root)?;
                children.push(guest_root);
                nested_grafts.push((
                    graft.namespace,
                    placement.nested(
                        source.bounds,
                        source.visible_bounds,
                        graft.scale_x,
                        graft.scale_y,
                    ),
                ));
            }
            node.set_children(children);
            if owner == TreeOwner::Host
                && source.id == tree.root
                && source.name.is_none()
                && let Some(root_name) = self.root_name
            {
                node.set_label(root_name);
            }
            let mut scoped = self.ids.scoped(owner);
            properties::apply(source, &mut node, &mut scoped, placement)?;
            if let Some(index) = collection_index(tree, source, &parents) {
                node.set_position_in_set(index);
            }
            text::apply(source, &mut node, &mut scoped, placement, &mut self.nodes)?;
            self.nodes.push((id, node));
        }
        for (namespace, guest_placement) in nested_grafts {
            if let Some(guest) = self.guests.get(&namespace) {
                self.emit_tree(
                    TreeOwner::Graft(namespace),
                    &guest.tree,
                    &guest.grafts,
                    guest_placement,
                )?;
            }
        }
        Ok(())
    }
}

fn resolve_focus(
    composed: &GraftedAccessibility<'_>,
    emitted_grafts: &BTreeSet<NamespaceId>,
    emitted_nodes: &BTreeSet<NativeId>,
    ids: &mut Ids,
    fallback_root: NativeId,
) -> Result<NativeId, IdsExhausted> {
    let mut owner = TreeOwner::Host;
    let mut tree = composed.host;
    let mut focused_graft = composed.host_focused_graft;
    let mut visited = BTreeSet::new();
    while let Some(namespace) = focused_graft {
        if !emitted_grafts.contains(&namespace) || !visited.insert(namespace) {
            break;
        }
        let Some(guest) = composed.guests.get(&namespace) else {
            break;
        };
        if !guest.tree.nodes.contains_key(&guest.tree.root) {
            break;
        }
        owner = TreeOwner::Graft(namespace);
        tree = &guest.tree;
        focused_graft = guest.focused_graft;
    }
    let candidate = if let Some(id) = tree.focus.filter(|id| tree.nodes.contains_key(id)) {
        ids.node(owner, id)?
    } else if owner != TreeOwner::Host && tree.nodes.contains_key(&tree.root) {
        ids.node(owner, tree.root)?
    } else {
        match composed
            .host
            .focus
            .filter(|id| composed.host.nodes.contains_key(id))
        {
            Some(id) => ids.node(TreeOwner::Host, id)?,
            None => fallback_root,
        }
    };
    Ok(if emitted_nodes.contains(&candidate) {
        candidate
    } else {
        fallback_root
    })
}

fn collection_index(
    tree: &AccessibilityTree,
    source: &AccessibleNode,
    parents: &BTreeMap<NodeId, NodeId>,
) -> Option<usize> {
    let item = source.item?;
    let mut parent = parents.get(&source.id);
    while let Some(id) = parent {
        let node = tree.nodes.get(id)?;
        if let Some(collection) = node.collection {
            return item
                .row
                .checked_mul(collection.columns.unwrap_or(1))?
                .checked_add(item.column);
        }
        parent = parents.get(id);
    }
    Some(item.row)
}

pub(super) fn rect(rect: CoreRect) -> Rect {
    Rect::new(
        rect.x.get(),
        rect.y.get(),
        (rect.x + rect.width).get(),
        (rect.y + rect.height).get(),
    )
}

fn role(role: &Role) -> NativeRole {
    match role {
        Role::Window => NativeRole::Window,
        Role::Text => NativeRole::Label,
        Role::Button => NativeRole::Button,
        Role::Checkbox => NativeRole::CheckBox,
        Role::RadioButton => NativeRole::RadioButton,
        Role::Switch => NativeRole::Switch,
        Role::Slider => NativeRole::Slider,
        Role::ProgressIndicator => NativeRole::ProgressIndicator,
        Role::TextInput => NativeRole::TextInput,
        Role::PasswordInput => NativeRole::PasswordInput,
        Role::TextArea => NativeRole::MultilineTextInput,
        Role::Image => NativeRole::Image,
        Role::Link => NativeRole::Link,
        Role::List => NativeRole::List,
        Role::ListItem => NativeRole::ListItem,
        Role::Menu => NativeRole::Menu,
        Role::MenuItem => NativeRole::MenuItem,
        Role::Dialog => NativeRole::Dialog,
        Role::Heading => NativeRole::Heading,
        Role::Tab => NativeRole::Tab,
        Role::TabList => NativeRole::TabList,
        Role::ScrollView => NativeRole::ScrollView,
        Role::ScrollBar => NativeRole::ScrollBar,
        Role::Group | Role::Custom(_) => NativeRole::Group,
    }
}

pub(super) fn actions(source: &AccessibleNode, node: &mut Node) {
    use accesskit::Action as Native;
    for action in &source.actions {
        let native = match action {
            ActionKind::Focus => Native::Focus,
            ActionKind::Activate => Native::Click,
            ActionKind::SetValue => Native::SetValue,
            ActionKind::Increment => Native::Increment,
            ActionKind::Decrement => Native::Decrement,
            ActionKind::ScrollIntoView => Native::ScrollIntoView,
            ActionKind::SetTextSelection => Native::SetTextSelection,
            ActionKind::ReplaceSelectedText => Native::ReplaceSelectedText,
            ActionKind::Scroll(Axis::Horizontal) => {
                node.add_action(Native::ScrollLeft);
                Native::ScrollRight
            }
            ActionKind::Scroll(Axis::Vertical) => {
                node.add_action(Native::ScrollUp);
                Native::ScrollDown
            }
            ActionKind::RevealCollectionItem => continue,
        };
        node.add_action(native);
    }
}
