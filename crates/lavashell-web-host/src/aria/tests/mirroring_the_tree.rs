// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_first_update_without_a_tree_is_ignored_until_one_arrives() {
    let mut mirror = AriaMirror::default();
    let partial = update(
        vec![(WINDOW, window(&[HEADING])), (HEADING, heading("Title"))],
        HEADING,
    );
    assert_eq!(mirror.publish(partial), []);
    assert_eq!(mirror.publish(first_update(SLIDER)), created_tree());
}

#[test]
fn a_first_tree_creates_every_element_in_order() {
    let mut mirror = AriaMirror::default();
    assert_eq!(mirror.publish(first_update(SLIDER)), created_tree());
}

#[test]
fn an_update_for_a_subtree_is_ignored() {
    let mut mirror = AriaMirror::default();
    let subtree = TreeUpdate {
        tree_id: TreeId(Uuid::from_u128(1)),
        ..first_update(SLIDER)
    };
    assert_eq!(mirror.publish(subtree), []);
    assert_eq!(
        mirror.publish(update(vec![(HEADING, heading("Title"))], HEADING)),
        []
    );
}

#[test]
fn an_update_reports_only_the_changed_properties() {
    let mut mirror = mirrored();
    let mut renamed = heading("Subtitle");
    renamed.set_disabled();
    assert_eq!(
        mirror.publish(update(vec![(HEADING, renamed)], SLIDER)),
        [
            AriaMutation::SetLabel {
                node: HEADING,
                label: Some("Subtitle".to_owned()),
            },
            AriaMutation::SetDisabled {
                node: HEADING,
                disabled: true,
            },
        ]
    );
    assert_eq!(
        mirror.publish(update(vec![(HEADING, heading("Subtitle"))], SLIDER)),
        [AriaMutation::SetDisabled {
            node: HEADING,
            disabled: false,
        }]
    );
    assert_eq!(
        mirror.publish(update(vec![(HEADING, heading("Subtitle"))], SLIDER)),
        []
    );
}

#[test]
fn a_node_left_out_of_its_parent_is_removed_and_the_rest_reordered() {
    let mut mirror = mirrored();
    assert_eq!(
        mirror.publish(update(
            vec![(WINDOW, window(&[GREETING, HEADING]))],
            HEADING
        )),
        [
            AriaMutation::RemoveElement(SLIDER),
            AriaMutation::SetParentAndOrder {
                node: GREETING,
                parent: WINDOW,
                index: 0,
            },
            AriaMutation::SetParentAndOrder {
                node: HEADING,
                parent: WINDOW,
                index: 1,
            },
        ]
    );
}

#[test]
fn a_new_child_is_created_and_placed() {
    let mut mirror = mirrored();
    let added = NodeId(9);
    let mut button = Node::new(Role::Button);
    button.set_label("Go");
    let mutations = mirror.publish(update(
        vec![
            (WINDOW, window(&[HEADING, SLIDER, GREETING, added])),
            (added, button),
        ],
        SLIDER,
    ));
    assert_eq!(
        mutations,
        [
            AriaMutation::CreateElement(added),
            AriaMutation::SetRole {
                node: added,
                role: Some("button"),
            },
            AriaMutation::SetLabel {
                node: added,
                label: Some("Go".to_owned()),
            },
            AriaMutation::SetParentAndOrder {
                node: HEADING,
                parent: WINDOW,
                index: 0,
            },
            AriaMutation::SetParentAndOrder {
                node: SLIDER,
                parent: WINDOW,
                index: 1,
            },
            AriaMutation::SetParentAndOrder {
                node: GREETING,
                parent: WINDOW,
                index: 2,
            },
            AriaMutation::SetParentAndOrder {
                node: added,
                parent: WINDOW,
                index: 3,
            },
        ]
    );
}

#[test]
fn the_states_and_values_are_written_as_aria_attributes() {
    let mut mirror = mirrored();
    let mut check = Node::new(Role::CheckBox);
    check.set_toggled(Toggled::Mixed);
    check.set_expanded(true);
    check.set_selected(false);
    check.set_read_only();
    check.set_required();
    check.set_busy();
    check.set_modal();
    check.set_invalid(Invalid::Spelling);
    check.set_live(Live::Assertive);
    check.set_role_description("tri-state switch");
    check.set_value("partly");
    assert_eq!(
        mirror.publish(update(vec![(GREETING, check)], SLIDER)),
        [
            AriaMutation::SetRole {
                node: GREETING,
                role: Some("checkbox"),
            },
            AriaMutation::SetText {
                node: GREETING,
                text: None,
            },
            AriaMutation::SetRoleDescription {
                node: GREETING,
                role_description: Some("tri-state switch".to_owned()),
            },
            AriaMutation::SetValueText {
                node: GREETING,
                value_text: Some("partly".to_owned()),
            },
            AriaMutation::SetChecked {
                node: GREETING,
                checked: Some("mixed"),
            },
            AriaMutation::SetExpanded {
                node: GREETING,
                expanded: Some(true),
            },
            AriaMutation::SetSelected {
                node: GREETING,
                selected: Some(false),
            },
            AriaMutation::SetInvalid {
                node: GREETING,
                invalid: Some("spelling"),
            },
            AriaMutation::SetLiveRegion {
                node: GREETING,
                live: Some("assertive"),
            },
            AriaMutation::SetReadOnly {
                node: GREETING,
                read_only: true,
            },
            AriaMutation::SetRequired {
                node: GREETING,
                required: true,
            },
            AriaMutation::SetBusy {
                node: GREETING,
                busy: true,
            },
            AriaMutation::SetModal {
                node: GREETING,
                modal: true,
            },
        ]
    );
}

#[test]
fn a_polite_region_is_live_and_an_off_region_is_not() {
    let mut mirror = mirrored();
    let live = |live| {
        let mut node = greeting();
        node.set_live(live);
        update(vec![(GREETING, node)], SLIDER)
    };
    assert_eq!(
        mirror.publish(live(Live::Polite)),
        [AriaMutation::SetLiveRegion {
            node: GREETING,
            live: Some("polite"),
        }]
    );
    assert_eq!(
        mirror.publish(live(Live::Off)),
        [AriaMutation::SetLiveRegion {
            node: GREETING,
            live: None,
        }]
    );
}

#[test]
fn clearing_removes_every_element_and_waits_for_a_new_tree() {
    let mut mirror = mirrored();
    assert_eq!(
        mirror.clear(),
        [WINDOW, HEADING, SLIDER, GREETING].map(AriaMutation::RemoveElement)
    );
    assert_eq!(mirror.clear(), []);
    assert_eq!(
        mirror.publish(update(vec![(HEADING, heading("Title"))], HEADING)),
        []
    );
    assert_eq!(mirror.publish(first_update(SLIDER)), created_tree());
}
