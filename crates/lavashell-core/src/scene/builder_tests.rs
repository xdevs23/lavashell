// SPDX-License-Identifier: GPL-3.0-only
use super::tree::test_changes::{fill, insert, square};
use super::tree::{
    ApplyError, Change, Content, NamespaceId, NamespaceIds, Node, SceneNodeId, SceneSnapshot,
    SceneTree,
};
use super::{ChangeSink, SceneBuilder};
use crate::retained::UnbalancedRestore;
use crate::test_error::TestResult;
use std::time::Duration;

fn leaf(id: u64) -> Result<Change, UnbalancedRestore> {
    Ok(insert(id, None, 0, fill(square())?))
}

fn leaves(snapshot: &SceneSnapshot) -> Vec<SceneNodeId> {
    (snapshot.at(Duration::ZERO).paint_order().leaves())
        .map(|leaf| leaf.key.node)
        .collect()
}

#[test]
fn a_snapshot_shows_the_changes_of_a_frame_once_the_frame_ends() -> TestResult {
    let mut builder = SceneBuilder::default();
    builder.change(leaf(1)?)?;
    assert!(builder.is_empty() && leaves(&builder.snapshot()).is_empty());
    builder.end_frame()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(1)]);
    Ok(())
}

#[test]
fn a_change_that_does_not_fit_leaves_the_snapshot_at_the_last_ended_frame() -> TestResult {
    let mut builder = SceneBuilder::default();
    builder.change(leaf(1)?)?;
    builder.end_frame()?;
    builder.change(leaf(2)?)?;
    assert_eq!(
        builder.change(leaf(2)?),
        Err(ApplyError::DuplicateNode(SceneNodeId(2)))
    );
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(1)]);
    Ok(())
}

#[test]
fn a_restart_after_a_change_that_does_not_fit_builds_the_next_frame_from_empty() -> TestResult {
    let mut builder = SceneBuilder::default();
    builder.change(leaf(1)?)?;
    builder.end_frame()?;
    assert_eq!(
        builder.change(leaf(1)?),
        Err(ApplyError::DuplicateNode(SceneNodeId(1)))
    );
    builder.restart()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(1)]);
    builder.change(leaf(2)?)?;
    builder.end_frame()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(2)]);
    Ok(())
}

#[test]
fn snapshots_share_a_lineage_until_the_builder_restarts() -> TestResult {
    let mut builder = SceneBuilder::default();
    builder.change(leaf(1)?)?;
    builder.end_frame()?;
    let first = builder.snapshot().lineage();
    builder.change(leaf(2)?)?;
    builder.end_frame()?;
    assert_eq!(builder.snapshot().lineage(), first);
    builder.restart()?;
    assert_eq!(builder.snapshot().lineage(), first);
    builder.end_frame()?;
    assert_ne!(builder.snapshot().lineage(), first);
    Ok(())
}

#[test]
fn a_restart_empties_the_snapshot_once_the_next_frame_ends() -> TestResult {
    let mut builder = SceneBuilder::default();
    builder.change(leaf(1)?)?;
    builder.end_frame()?;
    builder.restart()?;
    assert!(!builder.is_empty());
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(1)]);
    builder.end_frame()?;
    assert!(builder.is_empty() && leaves(&builder.snapshot()).is_empty());
    Ok(())
}

#[test]
fn the_size_counts_the_nodes_of_the_scene() -> TestResult {
    let mut builder = SceneBuilder::default();
    assert_eq!(builder.size(), 0);
    builder.change(leaf(1)?)?;
    builder.change(leaf(2)?)?;
    assert_eq!(builder.size(), 2);
    builder.change(Change::Remove { id: SceneNodeId(1) })?;
    builder.end_frame()?;
    assert_eq!(builder.size(), 1);
    builder.restart()?;
    assert_eq!(builder.size(), 0);
    Ok(())
}

fn graft(id: u64, namespace: NamespaceId) -> Change {
    insert(id, None, 0, Node::Leaf(Content::Graft(namespace)))
}

#[test]
fn a_grafted_scene_shows_its_frames_where_the_host_grafts_its_namespace() -> TestResult {
    let mut builder = SceneBuilder::default();
    let namespace = NamespaceIds::default().next_id()?;
    builder.create_namespace(namespace)?;
    builder.change(graft(1, namespace))?;
    builder.end_frame()?;
    let mut grafted = builder.grafted(namespace)?;
    grafted.change(leaf(7)?)?;
    assert_eq!(leaves(&builder.snapshot()), []);
    builder.grafted(namespace)?.end_frame()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(7)]);
    Ok(())
}

#[test]
fn a_host_restart_keeps_grafted_scenes_and_a_grafted_restart_empties_only_its_own() -> TestResult {
    let mut builder = SceneBuilder::default();
    let namespace = NamespaceIds::default().next_id()?;
    builder.create_namespace(namespace)?;
    builder.change(leaf(1)?)?;
    builder.change(graft(2, namespace))?;
    builder.grafted(namespace)?.change(leaf(7)?)?;
    builder.restart()?;
    builder.change(graft(2, namespace))?;
    builder.end_frame()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(7)]);
    builder.change(leaf(1)?)?;
    let mut grafted = builder.grafted(namespace)?;
    grafted.restart()?;
    grafted.end_frame()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(1)]);
    Ok(())
}

#[test]
fn every_grafted_scene_is_a_sink_of_its_own_and_the_root_is_none() -> TestResult {
    let mut builder = SceneBuilder::default();
    let mut ids = NamespaceIds::default();
    let (first, second) = (ids.next_id()?, ids.next_id()?);
    builder.create_namespace(first)?;
    builder.create_namespace(second)?;
    let first_id = builder.grafted(first)?.id();
    assert_eq!(builder.grafted(first)?.id(), first_id);
    assert!(builder.grafted(second)?.id() != first_id && builder.id() != first_id);
    assert_eq!(
        builder.grafted(SceneTree::ROOT).map(|grafted| grafted.id()),
        Err(ApplyError::RootNamespace)
    );
    builder.remove_namespace(first)?;
    assert_eq!(
        builder.grafted(first).map(|grafted| grafted.id()),
        Err(ApplyError::UnknownNamespace(first))
    );
    Ok(())
}

#[test]
fn removing_the_namespaces_drops_every_grafted_scene_and_keeps_the_root() -> TestResult {
    let mut builder = SceneBuilder::default();
    let mut ids = NamespaceIds::default();
    let (first, second) = (ids.next_id()?, ids.next_id()?);
    builder.create_namespace(first)?;
    builder.create_namespace(second)?;
    builder.change(leaf(1)?)?;
    builder.change(graft(2, first))?;
    builder.grafted(first)?.change(leaf(7)?)?;
    builder.remove_namespaces()?;
    builder.change(Change::Remove { id: SceneNodeId(2) })?;
    builder.end_frame()?;
    assert_eq!(leaves(&builder.snapshot()), [SceneNodeId(1)]);
    for namespace in [first, second] {
        assert_eq!(
            builder.grafted(namespace).map(|grafted| grafted.id()),
            Err(ApplyError::UnknownNamespace(namespace))
        );
    }
    builder.create_namespace(first)?;
    Ok(())
}
