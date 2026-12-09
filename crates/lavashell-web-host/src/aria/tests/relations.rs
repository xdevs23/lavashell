// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const FIELD: NodeId = NodeId(4);
const SAVE: NodeId = NodeId(5);
const SAVE_TEXT: NodeId = NodeId(6);

fn field_labelled_by_greeting() -> Node {
    let mut node = Node::new(Role::TextInput);
    node.set_labelled_by([GREETING]);
    node
}

fn label(text: &str) -> Node {
    let mut node = Node::new(Role::Label);
    node.set_value(text);
    node
}

fn save_button() -> Node {
    let mut node = Node::new(Role::Button);
    node.set_children([SAVE_TEXT]);
    node
}

fn mirrored_with_field_and_button() -> AriaMirror {
    let mut mirror = mirrored();
    let added = mirror.publish(update(
        vec![
            (WINDOW, window(&[HEADING, SLIDER, GREETING, FIELD, SAVE])),
            (GREETING, label("Hi")),
            (FIELD, field_labelled_by_greeting()),
            (SAVE, save_button()),
            (SAVE_TEXT, label("Save")),
        ],
        SLIDER,
    ));
    assert!(
        added.contains(&AriaMutation::SetLabel {
            node: FIELD,
            label: Some("Hi".to_owned()),
        }),
        "{added:?}"
    );
    assert!(
        !(added.iter()).any(
            |mutation| matches!(mutation, AriaMutation::SetLabel { node, .. } if *node == SAVE)
        ),
        "{added:?}"
    );
    mirror
}

#[test]
fn a_changed_labelling_node_relabels_the_nodes_it_labels() {
    let mut mirror = mirrored_with_field_and_button();
    assert_eq!(
        mirror.publish(update(vec![(GREETING, label("Name"))], SLIDER)),
        [
            AriaMutation::SetText {
                node: GREETING,
                text: Some("Name".to_owned()),
            },
            AriaMutation::SetLabel {
                node: FIELD,
                label: Some("Name".to_owned()),
            },
        ]
    );
}

#[test]
fn a_button_named_by_its_contents_leaves_its_name_to_the_text_it_holds() {
    let mut mirror = mirrored_with_field_and_button();
    assert_eq!(
        mirror.publish(update(vec![(SAVE_TEXT, label("Save all"))], SLIDER)),
        [AriaMutation::SetText {
            node: SAVE_TEXT,
            text: Some("Save all".to_owned()),
        }]
    );
}

fn list_of(size: usize) -> Node {
    let mut node = Node::new(Role::ListBox);
    node.set_children([FIELD]);
    node.set_size_of_set(size);
    node
}

fn first_option() -> Node {
    let mut node = Node::new(Role::ListBoxOption);
    node.set_described_by([GREETING]);
    node.set_controls([HEADING]);
    node.set_position_in_set(0);
    node
}

#[test]
fn descriptions_controlled_elements_and_set_positions_are_mirrored_on_the_item() {
    let mut mirror = mirrored();
    let listed = mirror.publish(update(
        vec![(SLIDER, list_of(3)), (FIELD, first_option())],
        SLIDER,
    ));
    for expected in [
        AriaMutation::SetDescribedBy {
            node: FIELD,
            described_by: vec![GREETING],
        },
        AriaMutation::SetControls {
            node: FIELD,
            controls: vec![HEADING],
        },
        AriaMutation::SetPositionInSet {
            node: FIELD,
            position_in_set: Some(1),
        },
        AriaMutation::SetSizeOfSet {
            node: FIELD,
            size_of_set: Some(3),
        },
    ] {
        assert!(listed.contains(&expected), "{expected:?} in {listed:?}");
    }
    assert!(
        !(listed.iter()).any(|mutation| matches!(mutation, AriaMutation::SetSizeOfSet { node, .. } if *node == SLIDER)),
        "{listed:?}"
    );
    assert_eq!(
        mirror.publish(update(vec![(SLIDER, list_of(4))], SLIDER)),
        [AriaMutation::SetSizeOfSet {
            node: FIELD,
            size_of_set: Some(4),
        }]
    );
    assert_eq!(
        mirror.publish(update(
            vec![(FIELD, Node::new(Role::ListBoxOption))],
            SLIDER
        )),
        [
            AriaMutation::SetDescribedBy {
                node: FIELD,
                described_by: Vec::new(),
            },
            AriaMutation::SetControls {
                node: FIELD,
                controls: Vec::new(),
            },
            AriaMutation::SetPositionInSet {
                node: FIELD,
                position_in_set: None,
            },
            AriaMutation::SetSizeOfSet {
                node: FIELD,
                size_of_set: None,
            },
        ]
    );
}

#[test]
fn a_named_element_holding_other_elements_is_labelled_instead_of_holding_text() {
    let mut mirror = mirrored();
    let mut named = window(&[HEADING, SLIDER, GREETING]);
    named.set_label("Notes");
    assert_eq!(
        mirror.publish(update(vec![(WINDOW, named)], SLIDER)),
        [AriaMutation::SetLabel {
            node: WINDOW,
            label: Some("Notes".to_owned()),
        }]
    );
    let mut emptied = window(&[]);
    emptied.set_label("Notes");
    let mutations = mirror.publish(update(vec![(WINDOW, emptied)], WINDOW));
    assert_eq!(
        mutations[..3],
        [HEADING, SLIDER, GREETING].map(AriaMutation::RemoveElement)
    );
    assert!(
        mutations.contains(&AriaMutation::SetText {
            node: WINDOW,
            text: Some("Notes".to_owned()),
        }),
        "{mutations:?}"
    );
}
