// SPDX-License-Identifier: GPL-3.0-only
use super::test_changes::{fill, insert, show_all, square};
use super::*;
use crate::test_error::TestResult;
use std::time::Duration;

fn painted_leaves(tree: &SceneTree) -> Vec<NodeKey> {
    let snapshot = tree.snapshot();
    let keys = (snapshot.at(Duration::ZERO).paint_order().leaves()).map(|leaf| leaf.key);
    keys.collect()
}

fn group() -> Node {
    Node::Group(Group::default())
}

#[test]
fn the_changes_that_rebuild_a_namespace_show_the_same_nodes_in_an_empty_tree() -> TestResult {
    let mut shown = SceneTree::default();
    show_all(
        &mut shown,
        [
            insert(1, None, 0, group()),
            insert(2, Some(1), 0, fill(square())?),
            insert(3, None, 1, fill(square())?),
            insert(4, Some(1), 0, group()),
            insert(5, Some(4), 0, fill(square())?),
            insert(6, None, 0, fill(square())?),
            Change::Move {
                id: SceneNodeId(3),
                parent: Some(SceneNodeId(4)),
                index: 1,
            },
        ],
    )?;
    let mut rebuilt = SceneTree::default();
    show_all(&mut rebuilt, shown.rebuilding_changes(SceneTree::ROOT)?)?;
    assert_eq!(painted_leaves(&rebuilt), painted_leaves(&shown));
    for parent in [None, Some(SceneNodeId(1)), Some(SceneNodeId(4))] {
        assert_eq!(
            rebuilt.children(SceneTree::ROOT, parent)?,
            shown.children(SceneTree::ROOT, parent)?
        );
    }
    Ok(())
}

#[test]
fn rebuilding_an_empty_namespace_lists_no_changes_and_an_unknown_namespace_fails() -> TestResult {
    let tree = SceneTree::default();
    assert!(tree.rebuilding_changes(SceneTree::ROOT)?.is_empty());
    let mut ids = NamespaceIds::default();
    let unknown = ids.next_id()?;
    assert_eq!(
        tree.rebuilding_changes(unknown)
            .map(|changes| changes.len()),
        Err(RebuildError::UnknownNamespace(unknown))
    );
    Ok(())
}
