// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::scene::DrawCommand;
use lavashell_core::scene::tree::{
    ApplyError, Change, Content, Node, Packet, SceneNodeId, SceneTree,
};
use std::sync::Arc;

pub fn show_all(
    tree: &mut SceneTree,
    changes: impl IntoIterator<Item = Change>,
) -> Result<(), ApplyError> {
    (changes.into_iter()).try_for_each(|change| tree.apply_change(SceneTree::ROOT, change))
}

pub fn insert(id: u64, parent: Option<u64>, index: u32, node: Node) -> Change {
    Change::Insert {
        id: SceneNodeId(id),
        parent: parent.map(SceneNodeId),
        index,
        node,
    }
}

pub fn tree_with_leaf(commands: impl Into<Arc<[DrawCommand]>>) -> Result<SceneTree, ApplyError> {
    tree_of_leaves([Content::Packet(Packet::new(commands.into())?)])
}

pub fn tree_of_leaves(leaves: impl IntoIterator<Item = Content>) -> Result<SceneTree, ApplyError> {
    let mut tree = SceneTree::default();
    let inserted = (0_u32..)
        .zip(leaves)
        .map(|(index, content)| insert(u64::from(index) + 1, None, index, Node::Leaf(content)));
    show_all(&mut tree, inserted)?;
    Ok(tree)
}
