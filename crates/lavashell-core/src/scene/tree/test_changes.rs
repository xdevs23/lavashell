// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Color;
use crate::units::DpExt;

pub(in crate::scene) const LEAF: NodeKey = NodeKey::new(SceneTree::ROOT, SceneNodeId(1));

pub(in crate::scene) fn with_leaf(
    commands: impl Into<Arc<[DrawCommand]>>,
) -> Result<SceneTree, ApplyError> {
    let mut tree = SceneTree::default();
    let packet = Packet::new(commands.into())?;
    tree.attach(LEAF, None, 0, StoredKind::Leaf(Content::Packet(packet)))?;
    Ok(tree)
}

pub(in crate::scene) fn show_all(
    tree: &mut SceneTree,
    changes: impl IntoIterator<Item = Change>,
) -> Result<(), ApplyError> {
    (changes.into_iter()).try_for_each(|change| tree.apply_change(SceneTree::ROOT, change))
}

pub(in crate::scene) fn create_namespace(tree: &mut SceneTree) -> NamespaceId {
    let last = (tree.namespaces.0.keys().last()).map_or(SceneTree::ROOT.0, |id| id.0);
    let id = NamespaceId(last + 1);
    let _replaced_in_namespaces = tree.namespaces.0.insert(id, Namespace::default());
    id
}

pub(in crate::scene) fn square() -> Rect {
    Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp())
}

pub(in crate::scene) fn white_fill(rect: Rect) -> DrawCommand {
    DrawCommand::Fill {
        shape: rect.into(),
        brush: Color::WHITE.into(),
    }
}

pub(in crate::scene) fn fill_content(rect: Rect) -> Result<Content, UnbalancedRestore> {
    Ok(Content::Packet(Packet::new(Arc::from([white_fill(rect)]))?))
}

pub(in crate::scene) fn fill(rect: Rect) -> Result<Node, UnbalancedRestore> {
    Ok(Node::Leaf(fill_content(rect)?))
}

pub(in crate::scene) fn insert(id: u64, parent: Option<u64>, index: usize, node: Node) -> Change {
    Change::Insert {
        id: SceneNodeId(id),
        parent: parent.map(SceneNodeId),
        index,
        node,
    }
}
