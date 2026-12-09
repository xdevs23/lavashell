// SPDX-License-Identifier: GPL-3.0-only
use super::MirroredAccessibility;
use crate::host::arrival::ArrivedAccessibility;
use crate::host::{GuestDetached, MalformedAccessibility};
use lavashell_core::accessibility::{
    AccessibleNode, AccessibleState, AccessibleText, AccessibleTextRun, ActionKinds, LiveRegion,
    Relations, Role,
};
use lavashell_core::geometry::Rect;
use lavashell_core::ui::NodeId;
use lavashell_core::units::DpExt;
use lavashell_hosting_protocol::{AccessibilityChange, AccessibilityRevision, UpdateBase};

#[derive(Debug, thiserror::Error)]
#[error("expected a mirrored accessibility tree")]
struct MissingTree;

fn node(id: u64, name: &str) -> AccessibleNode {
    AccessibleNode {
        id: NodeId(id),
        role: Role::Button,
        heading_level: None,
        name: Some(name.into()),
        description: None,
        value: None,
        bounds: Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp()),
        visible_bounds: None,
        children: Vec::new(),
        state: AccessibleState::default(),
        actions: ActionKinds::default(),
        relations: Relations::default(),
        live: LiveRegion::Off,
        range: None,
        collection: None,
        item: None,
        text: None,
    }
}

#[test]
fn applies_incremental_updates_and_hides_stale_tree_until_next_snapshot() -> Result<(), MissingTree>
{
    let mut mirror = MirroredAccessibility::default();
    assert!(mirror.tree().is_none());
    assert_eq!(mirror.revision(), None);

    let mut root = node(0, "Root");
    root.children = vec![NodeId(1)];
    let applied = mirror.apply(
        ArrivedAccessibility {
            revision: AccessibilityRevision(1),
            base: UpdateBase::Empty,
            root: NodeId(0),
            focus: Some(NodeId(1)),
            changes: vec![
                AccessibilityChange::Set(Box::new(root)),
                AccessibilityChange::Set(Box::new(node(1, "First"))),
            ],
        },
        true,
    );
    assert!(matches!(applied, Ok(AccessibilityRevision(1))));
    let tree = mirror.tree().ok_or(MissingTree)?;
    assert_eq!(tree.root, NodeId(0));
    assert_eq!(tree.focus, Some(NodeId(1)));
    assert_eq!(mirror.revision(), Some(tree.revision));

    mirror.hide();
    assert!(mirror.tree().is_none());
    assert_eq!(mirror.revision(), None);

    let in_flight_empty = mirror.apply(
        ArrivedAccessibility {
            revision: AccessibilityRevision(2),
            base: UpdateBase::Empty,
            root: NodeId(0),
            focus: None,
            changes: vec![AccessibilityChange::Set(Box::new(node(0, "Stale Empty")))],
        },
        false,
    );
    assert!(matches!(in_flight_empty, Ok(AccessibilityRevision(2))));
    assert!(mirror.tree().is_none());

    let mut updated_root = node(0, "Root");
    updated_root.children = vec![NodeId(2)];
    let in_flight = mirror.apply(
        ArrivedAccessibility {
            revision: AccessibilityRevision(3),
            base: UpdateBase::Previous(AccessibilityRevision(2)),
            root: NodeId(0),
            focus: None,
            changes: vec![
                AccessibilityChange::Set(Box::new(updated_root)),
                AccessibilityChange::Set(Box::new(node(2, "Second"))),
            ],
        },
        false,
    );
    assert!(matches!(in_flight, Ok(AccessibilityRevision(3))));
    assert!(mirror.tree().is_none());

    let fresh = mirror.apply(
        ArrivedAccessibility {
            revision: AccessibilityRevision(4),
            base: UpdateBase::Empty,
            root: NodeId(0),
            focus: None,
            changes: vec![AccessibilityChange::Set(Box::new(node(0, "Fresh")))],
        },
        true,
    );
    assert!(matches!(fresh, Ok(AccessibilityRevision(4))));
    let tree = mirror.tree().ok_or(MissingTree)?;
    assert_eq!(tree.nodes[&NodeId(0)].name.as_deref(), Some("Fresh"));

    let emptied = mirror.apply(
        ArrivedAccessibility {
            revision: AccessibilityRevision(5),
            base: UpdateBase::Previous(AccessibilityRevision(4)),
            root: NodeId(0),
            focus: None,
            changes: vec![AccessibilityChange::Remove(NodeId(0))],
        },
        true,
    );
    assert!(matches!(emptied, Ok(AccessibilityRevision(5))));
    assert!(mirror.tree().is_none());
    Ok(())
}

fn assert_malformed(root: NodeId, nodes: Vec<AccessibleNode>, expected: MalformedAccessibility) {
    let mut mirror = MirroredAccessibility::default();
    let outcome = mirror.apply(
        ArrivedAccessibility {
            revision: AccessibilityRevision(1),
            base: UpdateBase::Empty,
            root,
            focus: None,
            changes: nodes
                .into_iter()
                .map(|entry| AccessibilityChange::Set(Box::new(entry)))
                .collect(),
        },
        true,
    );
    assert!(matches!(
        outcome,
        Err(GuestDetached::InvalidAccessibility(actual)) if actual == expected
    ));
}

#[test]
fn rejects_malformed_trees_for_every_structural_invariant() {
    let mut dangling = node(0, "Root");
    dangling.children = vec![NodeId(99)];
    assert_malformed(
        NodeId(42),
        vec![node(0, "Root")],
        MalformedAccessibility::MissingRoot(NodeId(42)),
    );
    assert_malformed(
        NodeId(0),
        vec![dangling],
        MalformedAccessibility::DanglingChild {
            parent: NodeId(0),
            child: NodeId(99),
        },
    );
    let mut duplicate = node(0, "Root");
    duplicate.children = vec![NodeId(1), NodeId(1)];
    assert_malformed(
        NodeId(0),
        vec![duplicate, node(1, "Child")],
        MalformedAccessibility::DuplicateChild {
            parent: NodeId(0),
            child: NodeId(1),
        },
    );
    let mut parent = node(0, "Root");
    parent.children = vec![NodeId(1)];
    let mut cycle = node(1, "Cycle");
    cycle.children = vec![NodeId(0)];
    assert_malformed(
        NodeId(0),
        vec![parent, cycle],
        MalformedAccessibility::DuplicateChild {
            parent: NodeId(1),
            child: NodeId(0),
        },
    );
    assert_malformed(
        NodeId(0),
        vec![node(0, "Root"), node(7, "Orphan")],
        MalformedAccessibility::OrphanedNode(NodeId(7)),
    );
    let mut bad_relation = node(0, "Root");
    bad_relation.relations.labelled_by = vec![NodeId(55)];
    assert_malformed(
        NodeId(0),
        vec![bad_relation],
        MalformedAccessibility::DanglingRelation {
            node: NodeId(0),
            target: NodeId(55),
        },
    );
    let mut bad_text = node(0, "Root");
    bad_text.text = Some(AccessibleText {
        value: "a".into(),
        runs: vec![AccessibleTextRun {
            start: 0,
            text: "a".into(),
            line: 0,
            selectable_lengths: vec![usize::MAX, 2],
            ..AccessibleTextRun::default()
        }],
        ..AccessibleText::default()
    });
    assert_malformed(
        NodeId(0),
        vec![bad_text],
        MalformedAccessibility::InvalidTextRun { node: NodeId(0) },
    );
    let mut overflow_start = node(0, "Root");
    overflow_start.text = Some(AccessibleText {
        value: "ab".into(),
        runs: vec![AccessibleTextRun {
            start: usize::MAX,
            text: "ab".into(),
            line: 0,
            ..AccessibleTextRun::default()
        }],
        ..AccessibleText::default()
    });
    assert_malformed(
        NodeId(0),
        vec![overflow_start],
        MalformedAccessibility::InvalidTextRun { node: NodeId(0) },
    );
}
