// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn element_ids_are_scoped_per_mirror_instance() {
    let first = AriaIdScope::new(0);
    let second = AriaIdScope::new(1);
    assert_eq!(first.container_id(), "lavashell-aria-0");
    assert_eq!(second.container_id(), "lavashell-aria-1");
    assert_eq!(first.element_id(NodeId(7)), "lavashell-aria-0-7");
    assert_eq!(second.element_id(NodeId(7)), "lavashell-aria-1-7");
    assert_ne!(first.element_id(NodeId(7)), second.element_id(NodeId(7)));
    assert!(!first.element_id(NodeId(0)).contains(char::is_whitespace));
}

#[test]
fn element_ids_parse_back_only_for_matching_canonical_scope() {
    let scope = AriaIdScope::new(2);
    assert_eq!(
        scope.parse_element_id(&scope.element_id(NodeId(0))),
        Some(NodeId(0))
    );
    assert_eq!(
        scope.parse_element_id(&scope.element_id(NodeId(42))),
        Some(NodeId(42))
    );
    assert_eq!(scope.parse_element_id(&scope.container_id()), None);
    assert_eq!(scope.parse_element_id("lavashell-aria-3-42"), None);
    assert_eq!(scope.parse_element_id("lavashell-aria-02-42"), None);
    assert_eq!(scope.parse_element_id("lavashell-aria-2-042"), None);
    assert_eq!(scope.parse_element_id("lavashell-aria-2-+42"), None);
    assert_eq!(scope.parse_element_id("lavashell-aria-2-42-extra"), None);
    assert_eq!(scope.parse_element_id("other-2-42"), None);
}

#[test]
fn id_lists_join_scoped_ids_and_omit_empty_lists() {
    let scope = AriaIdScope::new(3);
    assert_eq!(scope.id_list(&[]), None);
    assert_eq!(
        scope.id_list(&[NodeId(4)]),
        Some(String::from("lavashell-aria-3-4"))
    );
    assert_eq!(
        scope.id_list(&[NodeId(4), NodeId(9), NodeId(2)]),
        Some(String::from(
            "lavashell-aria-3-4 lavashell-aria-3-9 lavashell-aria-3-2"
        ))
    );
}

#[test]
fn aria_booleans_and_numbers_format_valid_values_and_reject_non_finite() {
    assert_eq!(aria_bool(true), "true");
    assert_eq!(aria_bool(false), "false");
    assert_eq!(aria_number(0.0), Some(String::from("0")));
    assert_eq!(aria_number(-0.0), Some(String::from("0")));
    assert_eq!(aria_number(42.0), Some(String::from("42")));
    assert_eq!(aria_number(-3.5), Some(String::from("-3.5")));
    assert_eq!(aria_number(f64::NAN), None);
    assert_eq!(aria_number(f64::INFINITY), None);
    assert_eq!(aria_number(f64::NEG_INFINITY), None);
}

fn apply_dom_insert(order: &mut Vec<u64>, node: u64, target_index: usize) {
    let current = order.iter().position(|existing| *existing == node);
    let AriaChildPlacement::InsertBeforeIndex(before_index) =
        plan_child_placement(current, target_index)
    else {
        return;
    };
    let reference = order.get(before_index).copied();
    if let Some(existing) = current {
        assert_eq!(order.remove(existing), node);
    }
    match reference.and_then(|value| order.iter().position(|item| *item == value)) {
        Some(position) => order.insert(position, node),
        None => order.push(node),
    }
}

#[test]
fn child_placement_keeps_in_place_nodes_and_moves_forward_backward_or_new() {
    assert_eq!(
        plan_child_placement(Some(1), 1),
        AriaChildPlacement::AlreadyInPlace
    );
    assert_eq!(
        plan_child_placement(Some(0), 2),
        AriaChildPlacement::InsertBeforeIndex(3)
    );
    assert_eq!(
        plan_child_placement(Some(2), 0),
        AriaChildPlacement::InsertBeforeIndex(0)
    );
    assert_eq!(
        plan_child_placement(None, 1),
        AriaChildPlacement::InsertBeforeIndex(1)
    );

    let mut children = vec![1, 2, 3];
    apply_dom_insert(&mut children, 1, 2);
    assert_eq!(children, [2, 3, 1]);

    apply_dom_insert(&mut children, 1, 0);
    assert_eq!(children, [1, 2, 3]);

    apply_dom_insert(&mut children, 4, 1);
    assert_eq!(children, [1, 4, 2, 3]);

    let desired = [3, 1, 4, 2];
    for (index, node) in desired.into_iter().enumerate() {
        apply_dom_insert(&mut children, node, index);
    }
    assert_eq!(children, desired);
}
