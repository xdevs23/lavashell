// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use accesskit::{Invalid, Live, Node, Role, Toggled, TreeInfo, Uuid};
use lavashell_core::units::Dp;

const WINDOW: NodeId = NodeId(0);
const HEADING: NodeId = NodeId(1);
const SLIDER: NodeId = NodeId(2);
const GREETING: NodeId = NodeId(3);

fn window(children: &[NodeId]) -> Node {
    let mut node = Node::new(Role::Window);
    node.set_children(children);
    node
}

fn heading(label: &str) -> Node {
    let mut node = Node::new(Role::Heading);
    node.set_label(label);
    node.set_level(1);
    node
}

fn slider() -> Node {
    let mut node = Node::new(Role::Slider);
    node.set_numeric_value(5.0);
    node.set_min_numeric_value(0.0);
    node.set_max_numeric_value(10.0);
    node.set_bounds(accesskit::Rect {
        x0: 10.0,
        y0: 20.0,
        x1: 110.0,
        y1: 40.0,
    });
    node
}

fn greeting() -> Node {
    let mut node = Node::new(Role::Label);
    node.set_label("Hi");
    node
}

fn update(nodes: Vec<(NodeId, Node)>, focus: NodeId) -> TreeUpdate {
    TreeUpdate {
        nodes,
        tree: None,
        tree_id: TreeId::ROOT,
        focus,
    }
}

fn first_update(focus: NodeId) -> TreeUpdate {
    TreeUpdate {
        tree: Some(TreeInfo::new(WINDOW)),
        ..update(
            vec![
                (WINDOW, window(&[HEADING, SLIDER, GREETING])),
                (HEADING, heading("Title")),
                (SLIDER, slider()),
                (GREETING, greeting()),
            ],
            focus,
        )
    }
}

fn mirrored() -> AriaMirror {
    let mut mirror = AriaMirror::default();
    assert_eq!(mirror.publish(first_update(SLIDER)), created_tree());
    mirror
}

fn created_tree() -> Vec<AriaMutation> {
    vec![
        AriaMutation::CreateElement(WINDOW),
        AriaMutation::CreateElement(HEADING),
        AriaMutation::SetRole {
            node: HEADING,
            role: Some("heading"),
        },
        AriaMutation::SetLabel {
            node: HEADING,
            label: Some("Title".to_owned()),
        },
        AriaMutation::SetLevel {
            node: HEADING,
            level: Some(2),
        },
        AriaMutation::CreateElement(SLIDER),
        AriaMutation::SetRole {
            node: SLIDER,
            role: Some("slider"),
        },
        AriaMutation::SetValueRange {
            node: SLIDER,
            value_range: Some(ValueRange {
                now: Some(5.0),
                min: Some(0.0),
                max: Some(10.0),
            }),
        },
        AriaMutation::SetBoundsCss {
            node: SLIDER,
            bounds: Some(Rect::new(
                Dp::new(10.0),
                Dp::new(20.0),
                Dp::new(100.0),
                Dp::new(20.0),
            )),
        },
        AriaMutation::CreateElement(GREETING),
        AriaMutation::SetText {
            node: GREETING,
            text: Some("Hi".to_owned()),
        },
        AriaMutation::SetRoot(WINDOW),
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
    ]
}

mod actions;
mod focus;
mod mirror_plan;
mod mirroring_the_tree;
mod relations;
