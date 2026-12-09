// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_test_fixtures::issued_surface_id;

fn published_tree(
    request: Option<AccessibilityRequest>,
) -> Result<Box<TreeUpdate>, AccessibilityTestError> {
    match request {
        Some(AccessibilityRequest::Publish { tree, .. }) => Ok(tree),
        _ => Err(AccessibilityTestError::NotPublished),
    }
}

#[test]
fn a_surface_publishes_only_while_an_assistive_technology_reads_a_tree_with_nodes()
-> Result<(), AccessibilityTestError> {
    let surface = issued_surface_id(1)?;
    let mut state = SurfaceAccessibility::new(Some("Window".into()));
    let tree = tree();
    let composed = host_only(&tree);
    assert_eq!(
        publish_composed(&mut state, surface, &composed, Republish::Always)?,
        None
    );
    state.activate();
    assert_ne!(
        publish_composed(&mut state, surface, &composed, Republish::Always)?,
        None
    );
    state.deactivate();
    assert_eq!(
        publish_composed(&mut state, surface, &composed, Republish::Always)?,
        None
    );
    state.activate();
    let empty = AccessibilityTree::default();
    let empty_composed = host_only(&empty);
    assert_eq!(
        publish_composed(&mut state, surface, &empty_composed, Republish::Always)?,
        None
    );
    Ok(())
}

#[test]
fn a_surface_publishes_each_revision_once_and_again_when_asked()
-> Result<(), AccessibilityTestError> {
    let surface = issued_surface_id(1)?;
    let mut state = SurfaceAccessibility::new(Some("Window".into()));
    state.activate();
    let mut tree = tree();
    let composed = host_only(&tree);
    assert_ne!(
        publish_composed(&mut state, surface, &composed, Republish::WhenChanged)?,
        None
    );
    assert_eq!(
        publish_composed(&mut state, surface, &composed, Republish::WhenChanged)?,
        None
    );
    node_mut(&mut tree, NodeId(1))?.name = Some("Changed".into());
    tree.revision += 1;
    let composed = host_only(&tree);
    let changed = publish_composed(&mut state, surface, &composed, Republish::WhenChanged)?;
    let changed = published_tree(changed)?;
    let again = publish_composed(&mut state, surface, &composed, Republish::Always)?;
    assert_eq!(published_tree(again)?, changed);
    Ok(())
}

#[test]
fn a_root_without_a_name_has_the_name_of_the_surface() -> Result<(), AccessibilityTestError> {
    let surface = issued_surface_id(1)?;
    let mut tree = tree();
    root_mut(&mut tree)?.name = None;
    let mut state = SurfaceAccessibility::new(Some("Window".into()));
    state.activate();
    let composed = host_only(&tree);
    let published = published_tree(publish_composed(
        &mut state,
        surface,
        &composed,
        Republish::Always,
    )?)?;
    let root = &native_node(&published, NativeRole::Window)?.1;
    assert_eq!(root.label(), Some("Window"));
    Ok(())
}

#[test]
fn a_surface_maps_actions_only_while_an_assistive_technology_reads_it()
-> Result<(), AccessibilityTestError> {
    let surface = issued_surface_id(1)?;
    let tree = tree();
    let composed = host_only(&tree);
    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let button = state.ids.node(TreeOwner::Host, NodeId(1))?;
    let click = || request(Action::Click, button, None);
    assert_ne!(
        publish_composed(&mut state, surface, &composed, Republish::Always)?,
        None
    );
    assert!(state.action(click(), &composed).is_some());
    state.deactivate();
    assert_eq!(state.action(click(), &composed), None);
    Ok(())
}
