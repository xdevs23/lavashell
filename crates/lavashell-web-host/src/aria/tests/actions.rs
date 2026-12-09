// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn an_action_on_a_shown_element_is_requested_from_the_tree() {
    let mirror = mirrored();
    let act = |kind| mirror.action_request(AriaAction { node: SLIDER, kind });
    let requested = |action, data| {
        Some(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: SLIDER,
            data,
        })
    };
    assert_eq!(act(AriaActionKind::Focus), requested(Action::Focus, None));
    assert_eq!(act(AriaActionKind::Click), requested(Action::Click, None));
    assert_eq!(
        act(AriaActionKind::Increment),
        requested(Action::Increment, None)
    );
    assert_eq!(
        act(AriaActionKind::Decrement),
        requested(Action::Decrement, None)
    );
    assert_eq!(
        act(AriaActionKind::SetValue("7".to_owned())),
        requested(Action::SetValue, Some(ActionData::Value("7".into())))
    );
    assert_eq!(
        act(AriaActionKind::SetNumericValue(7.5)),
        requested(Action::SetValue, Some(ActionData::NumericValue(7.5)))
    );
}

#[test]
fn an_action_on_an_element_never_shown_is_dropped() {
    let mut mirror = mirrored();
    let click = |node| AriaAction {
        node,
        kind: AriaActionKind::Click,
    };
    assert_eq!(mirror.action_request(click(NodeId(42))), None);
    assert_eq!(mirror.clear().len(), 4);
    assert_eq!(mirror.action_request(click(SLIDER)), None);
}
