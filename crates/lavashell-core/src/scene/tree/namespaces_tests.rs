// SPDX-License-Identifier: GPL-3.0-only
use super::test_changes::{fill, insert, square};
use super::*;
use crate::geometry::{Point, Size, Viewport};
use crate::scene::Affine;
use crate::shape::{Corners, RoundedRect};
use crate::test_error::{TestError, TestResult};
use crate::units::{Density, Dp, DpExt};
use std::time::Duration;

fn painted_leaves(tree: &SceneTree) -> Vec<NodeKey> {
    let snapshot = tree.snapshot();
    let keys = (snapshot.at(Duration::ZERO).paint_order().leaves()).map(|leaf| leaf.key);
    keys.collect()
}

fn graft(id: u64, namespace: NamespaceId) -> Change {
    insert(id, None, 0, Node::Leaf(Content::Graft(namespace)))
}

fn created<const N: usize>(tree: &mut SceneTree) -> Result<[NamespaceId; N], TestError> {
    let mut ids = NamespaceIds::default();
    let mut created = [SceneTree::ROOT; N];
    for namespace in &mut created {
        *namespace = ids.next_id()?;
        tree.create_namespace(*namespace)?;
    }
    Ok(created)
}

#[test]
fn every_created_namespace_is_a_new_one_that_takes_changes_of_its_own() -> TestResult {
    let mut tree = SceneTree::default();
    let [first, second] = created(&mut tree)?;
    assert!(first != second && first != SceneTree::ROOT && second != SceneTree::ROOT);
    assert_eq!(
        tree.create_namespace(first),
        Err(ApplyError::DuplicateNamespace(first))
    );
    assert_eq!(
        tree.create_namespace(SceneTree::ROOT),
        Err(ApplyError::RootNamespace)
    );
    tree.apply_change(first, insert(1, None, 0, fill(square())?))?;
    tree.apply_change(second, insert(1, None, 0, fill(square())?))?;
    tree.apply_change(SceneTree::ROOT, graft(1, second))?;
    assert_eq!(
        painted_leaves(&tree),
        [NodeKey::new(second, SceneNodeId(1))]
    );
    Ok(())
}

#[test]
fn removing_a_namespace_removes_its_nodes_and_frees_the_namespaces_it_grafted() -> TestResult {
    let mut tree = SceneTree::default();
    let [outer, inner] = created(&mut tree)?;
    tree.apply_change(inner, insert(1, None, 0, fill(square())?))?;
    let group = insert(1, None, 0, Node::Group(Group::default()));
    tree.apply_change(outer, group)?;
    tree.apply_change(outer, insert(2, Some(1), 0, fill(square())?))?;
    tree.apply_change(
        outer,
        insert(3, Some(1), 1, Node::Leaf(Content::Graft(inner))),
    )?;
    tree.apply_change(SceneTree::ROOT, graft(1, outer))?;
    assert_eq!(tree.len(), 5);
    tree.remove_namespace(outer)?;
    assert_eq!((tree.len(), painted_leaves(&tree)), (2, Vec::new()));
    let unknown = tree.apply_change(outer, insert(1, None, 0, fill(square())?));
    assert_eq!(unknown, Err(ApplyError::UnknownNamespace(outer)));
    tree.apply_change(SceneTree::ROOT, graft(2, inner))?;
    assert_eq!(painted_leaves(&tree), [NodeKey::new(inner, SceneNodeId(1))]);
    Ok(())
}

#[test]
fn the_root_namespace_is_never_removed_and_an_unknown_one_fails_to_be() -> TestResult {
    let mut tree = SceneTree::default();
    let [namespace] = created(&mut tree)?;
    tree.remove_namespace(namespace)?;
    assert_eq!(
        tree.remove_namespace(namespace),
        Err(ApplyError::UnknownNamespace(namespace))
    );
    assert_eq!(
        tree.remove_namespace(SceneTree::ROOT),
        Err(ApplyError::RootNamespace)
    );
    Ok(())
}

#[test]
fn a_cleared_namespace_stays_grafted_and_shows_what_it_takes_next() -> TestResult {
    let mut tree = SceneTree::default();
    let [namespace] = created(&mut tree)?;
    tree.apply_change(namespace, insert(1, None, 0, fill(square())?))?;
    tree.apply_change(SceneTree::ROOT, graft(9, namespace))?;
    tree.clear_namespace(namespace)?;
    assert_eq!((tree.len(), painted_leaves(&tree)), (1, Vec::new()));
    tree.apply_change(namespace, insert(1, None, 0, fill(square())?))?;
    assert_eq!(
        painted_leaves(&tree),
        [NodeKey::new(namespace, SceneNodeId(1))]
    );
    let again = tree.apply_change(SceneTree::ROOT, graft(10, namespace));
    assert_eq!(again, Err(ApplyError::AlreadyGrafted(namespace)));
    Ok(())
}

#[test]
fn a_graft_of_a_namespace_the_tree_does_not_hold_fails() -> TestResult {
    let mut tree = SceneTree::default();
    let held_elsewhere = NamespaceIds::default().next_id()?;
    let unknown = tree.apply_change(SceneTree::ROOT, graft(1, held_elsewhere));
    assert_eq!(unknown, Err(ApplyError::UnknownNamespace(held_elsewhere)));
    tree.apply_change(SceneTree::ROOT, insert(2, None, 0, fill(square())?))?;
    let swapped = Change::SetContent {
        id: SceneNodeId(2),
        content: Content::Graft(held_elsewhere),
    };
    let unknown = tree.apply_change(SceneTree::ROOT, swapped);
    assert_eq!(unknown, Err(ApplyError::UnknownNamespace(held_elsewhere)));
    assert_eq!(tree.len(), 1);
    Ok(())
}

#[test]
fn a_removed_namespace_is_no_longer_grafted_and_grafting_it_again_fails() -> TestResult {
    let mut tree = SceneTree::default();
    let [namespace] = created(&mut tree)?;
    tree.apply_change(namespace, insert(1, None, 0, fill(square())?))?;
    tree.apply_change(SceneTree::ROOT, graft(1, namespace))?;
    tree.remove_namespace(namespace)?;
    assert!(!tree.is_grafted(namespace));
    let again = tree.apply_change(SceneTree::ROOT, graft(2, namespace));
    assert_eq!(again, Err(ApplyError::UnknownNamespace(namespace)));
    tree.apply_change(SceneTree::ROOT, Change::Remove { id: SceneNodeId(1) })?;
    assert_eq!(painted_leaves(&tree), Vec::new());
    Ok(())
}

const VIEWPORT: Viewport = Viewport::new(Size::new(Dp::new(200.0), Dp::new(100.0)), Density::ONE);

fn graft_box() -> Rect {
    Rect::new(50.dp(), 20.dp(), 60.dp(), 40.dp())
}

fn boxed_graft(namespace: NamespaceId) -> [Change; 2] {
    let placed = GroupValues {
        transform: Affine::translate(Point::new(graft_box().x, graft_box().y)),
        clip: Some(RoundedRect::new(
            Rect::from_size(graft_box().size()),
            Corners::default(),
        )),
        ..GroupValues::default()
    };
    [
        insert(1, None, 0, Node::Group(placed.into())),
        insert(2, Some(1), 0, Node::Leaf(Content::Graft(namespace))),
    ]
}

struct Grafted {
    tree: SceneTree,
    namespace: NamespaceId,
    damage: DamageTracker,
}

impl Grafted {
    fn showing(content: Node) -> Result<Self, TestError> {
        let mut tree = SceneTree::default();
        let [namespace] = created(&mut tree)?;
        tree.apply_change(namespace, insert(1, None, 0, content))?;
        for change in boxed_graft(namespace) {
            tree.apply_change(SceneTree::ROOT, change)?;
        }
        let mut grafted = Self {
            tree,
            namespace,
            damage: DamageTracker::default(),
        };
        assert_eq!(grafted.damage(), Some(Rect::from_size(VIEWPORT.size)));
        assert_eq!(grafted.damage(), None);
        Ok(grafted)
    }

    fn damage(&mut self) -> Option<Rect> {
        let snapshot = self.tree.snapshot();
        self.damage.damage(snapshot.at(Duration::ZERO), VIEWPORT)
    }
}

#[test]
fn a_change_inside_a_grafted_namespace_damages_only_what_shows_inside_the_graft_box() -> TestResult
{
    let mut grafted = Grafted::showing(fill(Rect::new(4.dp(), 4.dp(), 10.dp(), 10.dp()))?)?;
    let moved = Change::SetContent {
        id: SceneNodeId(1),
        content: test_changes::fill_content(Rect::new(20.dp(), 10.dp(), 10.dp(), 10.dp()))?,
    };
    grafted.tree.apply_change(grafted.namespace, moved)?;
    let both = Rect::new(53.dp(), 23.dp(), 28.dp(), 18.dp());
    assert_eq!(grafted.damage(), Some(both));
    let oversized = Change::SetContent {
        id: SceneNodeId(1),
        content: test_changes::fill_content(Rect::new(-30.dp(), -30.dp(), 500.dp(), 500.dp()))?,
    };
    grafted.tree.apply_change(grafted.namespace, oversized)?;
    assert_eq!(grafted.damage(), Some(graft_box()));
    Ok(())
}

#[test]
fn removing_a_grafted_namespace_damages_what_it_showed_inside_the_graft_box() -> TestResult {
    let everywhere = Rect::new(-30.dp(), -30.dp(), 500.dp(), 500.dp());
    let mut grafted = Grafted::showing(fill(everywhere)?)?;
    grafted.tree.remove_namespace(grafted.namespace)?;
    assert_eq!(grafted.damage(), Some(graft_box()));
    assert_eq!(grafted.damage(), None);
    Ok(())
}
