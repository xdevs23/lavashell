// SPDX-License-Identifier: GPL-3.0-only
use crate::accessibility::{AccessibleAction, AccessibleActionKind};
use accesskit::{Action, ActionData, ActionRequest, Orientation, ScrollUnit, TextSelection};
use accesskit_consumer::{NodeRef, TextPosition, common_filter};
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ScrollAxis {
    Vertical,
    Horizontal,
}

impl ScrollAxis {
    fn of_orientation(orientation: Option<Orientation>) -> Self {
        match orientation {
            Some(Orientation::Horizontal) => Self::Horizontal,
            Some(Orientation::Vertical) | None => Self::Vertical,
        }
    }

    fn crossing(self) -> Self {
        match self {
            Self::Vertical => Self::Horizontal,
            Self::Horizontal => Self::Vertical,
        }
    }

    fn forward(self) -> Action {
        match self {
            Self::Vertical => Action::ScrollDown,
            Self::Horizontal => Action::ScrollRight,
        }
    }

    fn backward(self) -> Action {
        match self {
            Self::Vertical => Action::ScrollUp,
            Self::Horizontal => Action::ScrollLeft,
        }
    }
}

pub(super) fn scroll_axis(node: &NodeRef<'_>) -> ScrollAxis {
    let declared = ScrollAxis::of_orientation(node.orientation());
    let scrolls = |axis: &ScrollAxis| {
        [axis.forward(), axis.backward()]
            .into_iter()
            .any(|action| node.supports_action(action, &common_filter))
    };
    [declared, declared.crossing()]
        .into_iter()
        .find(scrolls)
        .unwrap_or(declared)
}

pub(super) fn offered_actions(
    node: &NodeRef<'_>,
    accessibility_focused: bool,
) -> BTreeSet<AccessibleActionKind> {
    (AccessibleActionKind::ALL.into_iter())
        .filter(|kind| is_offered(node, *kind, accessibility_focused))
        .collect()
}

pub(super) fn action_request(
    node: &NodeRef<'_>,
    action: AccessibleAction,
) -> Option<ActionRequest> {
    let requested = platform_action(node, action.kind())?;
    let data = match action {
        AccessibleAction::ScrollForward | AccessibleAction::ScrollBackward => {
            Some(ActionData::ScrollUnit(ScrollUnit::Page))
        }
        AccessibleAction::SetText(text) => Some(ActionData::Value(text.into())),
        AccessibleAction::SetSelection(selection) => Some(ActionData::SetTextSelection(
            text_selection(node, selection)?,
        )),
        AccessibleAction::SetProgress(value) if value.is_finite() => {
            Some(ActionData::NumericValue(value))
        }
        AccessibleAction::SetProgress(_) => return None,
        AccessibleAction::Click
        | AccessibleAction::LongClick
        | AccessibleAction::Focus
        | AccessibleAction::ClearFocus
        | AccessibleAction::AccessibilityFocus
        | AccessibleAction::ClearAccessibilityFocus
        | AccessibleAction::Expand
        | AccessibleAction::Collapse
        | AccessibleAction::ShowOnScreen => None,
    };
    let (target_node, target_tree) = node.locate();
    Some(ActionRequest {
        action: requested,
        target_tree,
        target_node,
        data,
    })
}

pub(super) fn is_offered(
    node: &NodeRef<'_>,
    kind: AccessibleActionKind,
    accessibility_focused: bool,
) -> bool {
    match kind {
        AccessibleActionKind::AccessibilityFocus => !accessibility_focused,
        AccessibleActionKind::ClearAccessibilityFocus => accessibility_focused,
        kind => platform_action(node, kind).is_some(),
    }
}

fn platform_action(node: &NodeRef<'_>, kind: AccessibleActionKind) -> Option<Action> {
    let action = requested_action(node, kind)?;
    let available = !node.is_disabled()
        && fits_state(node, kind)
        && node.supports_action(action, &common_filter);
    available.then_some(action)
}

fn fits_state(node: &NodeRef<'_>, kind: AccessibleActionKind) -> bool {
    match kind {
        AccessibleActionKind::Focus => !node.is_focused(),
        AccessibleActionKind::ClearFocus => node.is_focused(),
        AccessibleActionKind::Expand => node.data().is_expanded() != Some(true),
        AccessibleActionKind::Collapse => node.data().is_expanded() != Some(false),
        AccessibleActionKind::SetText => node.is_text_input() && !node.is_read_only(),
        AccessibleActionKind::SetSelection => node.supports_text_ranges(),
        AccessibleActionKind::SetProgress => node.numeric_value().is_some(),
        AccessibleActionKind::Click
        | AccessibleActionKind::LongClick
        | AccessibleActionKind::AccessibilityFocus
        | AccessibleActionKind::ClearAccessibilityFocus
        | AccessibleActionKind::ScrollForward
        | AccessibleActionKind::ScrollBackward
        | AccessibleActionKind::ShowOnScreen => true,
    }
}

fn requested_action(node: &NodeRef<'_>, kind: AccessibleActionKind) -> Option<Action> {
    Some(match kind {
        AccessibleActionKind::Click => Action::Click,
        AccessibleActionKind::LongClick => Action::ShowContextMenu,
        AccessibleActionKind::Focus => Action::Focus,
        AccessibleActionKind::ClearFocus => Action::Blur,
        AccessibleActionKind::ScrollForward => scroll_axis(node).forward(),
        AccessibleActionKind::ScrollBackward => scroll_axis(node).backward(),
        AccessibleActionKind::Expand => Action::Expand,
        AccessibleActionKind::Collapse => Action::Collapse,
        AccessibleActionKind::SetText | AccessibleActionKind::SetProgress => Action::SetValue,
        AccessibleActionKind::SetSelection => Action::SetTextSelection,
        AccessibleActionKind::ShowOnScreen => Action::ScrollIntoView,
        AccessibleActionKind::AccessibilityFocus
        | AccessibleActionKind::ClearAccessibilityFocus => return None,
    })
}

fn text_selection(node: &NodeRef<'_>, selection: Range<u32>) -> Option<TextSelection> {
    let position = |index: u32| {
        let index = usize::try_from(index).ok()?;
        (node.text_position_from_global_utf16_index(index)).map(TextPosition::to_raw)
    };
    Some(TextSelection {
        anchor: position(selection.start)?,
        focus: position(selection.end)?,
    })
}
