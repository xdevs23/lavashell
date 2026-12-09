// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BUTTON, CHECK, FIELD, Fixture, Host, LIST, MENU, Published, ROW, SLIDER, TestError, published,
    selection,
};
use crate::accessibility::{
    AccessibleAction, AccessibleActionKind, AccessibleActionOutcome, AccessibleChange,
    AccessibleState, AccessibleView, FocusKind,
};
use crate::tests::host_surface::first_surface;
use accesskit::{Action, ActionData, ActionRequest, NodeId, Orientation, ScrollUnit, TreeId};
use lavashell_platform::AccessibilityEvent;
use std::ops::Range;

fn requested(target_node: NodeId, action: Action, data: Option<ActionData>) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node,
        data,
    }
}

impl Host {
    fn requested_actions(&self) -> Result<Vec<ActionRequest>, TestError> {
        let surface = first_surface()?;
        (self.accessibility_events()?.into_iter())
            .map(|event| match event {
                AccessibilityEvent::Action(on, request) if on == surface => Ok(request),
                other => Err(TestError::UnexpectedAccessibilityEvent(other)),
            })
            .collect()
    }

    fn assert_requests(
        &mut self,
        view: AccessibleView,
        action: AccessibleAction,
        expected: ActionRequest,
    ) -> Result<(), TestError> {
        assert_eq!(
            self.perform(view, action)?,
            AccessibleActionOutcome::Requested
        );
        assert_eq!(self.requested_actions()?, [expected]);
        Ok(())
    }

    fn assert_refuses(
        &mut self,
        view: AccessibleView,
        action: AccessibleAction,
        outcome: AccessibleActionOutcome,
    ) -> Result<(), TestError> {
        assert_eq!(self.perform(view, action)?, outcome);
        assert_eq!(self.requested_actions()?, []);
        Ok(())
    }
}

#[test]
fn clicks_and_long_clicks_become_clicks_and_context_menu_requests() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    host.assert_requests(
        views.button,
        AccessibleAction::Click,
        requested(BUTTON, Action::Click, None),
    )?;
    host.assert_requests(
        views.check,
        AccessibleAction::Click,
        requested(CHECK, Action::Click, None),
    )?;
    host.assert_requests(
        views.button,
        AccessibleAction::LongClick,
        requested(BUTTON, Action::ShowContextMenu, None),
    )?;
    host.assert_requests(
        views.button,
        AccessibleAction::ShowOnScreen,
        requested(BUTTON, Action::ScrollIntoView, None),
    )?;
    assert_eq!(recorded.take(), []);
    Ok(())
}

#[test]
fn input_focus_is_requested_and_cleared_through_focus_and_blur() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.assert_requests(
        views.field,
        AccessibleAction::Focus,
        requested(FIELD, Action::Focus, None),
    )?;
    host.assert_refuses(
        views.field,
        AccessibleAction::ClearFocus,
        AccessibleActionOutcome::NotOffered,
    )?;
    host.publish_first_tree(Fixture::new().focused_on(FIELD).update())?;
    host.focus_window(true)?;
    host.assert_refuses(
        views.field,
        AccessibleAction::Focus,
        AccessibleActionOutcome::NotOffered,
    )?;
    host.assert_requests(
        views.field,
        AccessibleAction::ClearFocus,
        requested(FIELD, Action::Blur, None),
    )?;
    Ok(())
}

#[test]
fn scrolling_forward_and_backward_follows_the_axis_of_the_scroll_view() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let page = || Some(ActionData::ScrollUnit(ScrollUnit::Page));
    host.assert_requests(
        views.list,
        AccessibleAction::ScrollForward,
        requested(LIST, Action::ScrollDown, page()),
    )?;
    host.assert_requests(
        views.list,
        AccessibleAction::ScrollBackward,
        requested(LIST, Action::ScrollUp, page()),
    )?;
    host.assert_requests(
        views.row,
        AccessibleAction::ScrollForward,
        requested(ROW, Action::ScrollRight, page()),
    )?;
    host.assert_requests(
        views.row,
        AccessibleAction::ScrollBackward,
        requested(ROW, Action::ScrollLeft, page()),
    )?;
    host.assert_refuses(
        views.button,
        AccessibleAction::ScrollForward,
        AccessibleActionOutcome::NotOffered,
    )?;
    Ok(())
}

#[test]
fn a_scroll_view_without_scroll_actions_on_its_orientation_scrolls_along_its_other_axis()
-> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.publish_first_tree(
        Fixture::new()
            .changed(LIST, |list| list.set_orientation(Orientation::Horizontal))
            .changed(ROW, |row| row.set_orientation(Orientation::Vertical))
            .update(),
    )?;
    let page = || Some(ActionData::ScrollUnit(ScrollUnit::Page));
    host.assert_requests(
        views.list,
        AccessibleAction::ScrollForward,
        requested(LIST, Action::ScrollDown, page()),
    )?;
    host.assert_requests(
        views.row,
        AccessibleAction::ScrollBackward,
        requested(ROW, Action::ScrollLeft, page()),
    )?;
    Ok(())
}

#[test]
fn expanding_and_collapsing_follow_the_expanded_state() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.assert_refuses(
        views.menu,
        AccessibleAction::Collapse,
        AccessibleActionOutcome::NotOffered,
    )?;
    host.assert_requests(
        views.menu,
        AccessibleAction::Expand,
        requested(MENU, Action::Expand, None),
    )?;
    host.publish_first_tree(
        Fixture::new()
            .changed(MENU, |menu| menu.set_expanded(true))
            .update(),
    )?;
    host.assert_refuses(
        views.menu,
        AccessibleAction::Expand,
        AccessibleActionOutcome::NotOffered,
    )?;
    host.assert_requests(
        views.menu,
        AccessibleAction::Collapse,
        requested(MENU, Action::Collapse, None),
    )?;
    Ok(())
}

#[test]
fn setting_text_and_progress_become_value_requests() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.assert_requests(
        views.field,
        AccessibleAction::SetText("hi".to_owned()),
        requested(
            FIELD,
            Action::SetValue,
            Some(ActionData::Value("hi".into())),
        ),
    )?;
    host.assert_requests(
        views.slider,
        AccessibleAction::SetProgress(7.5),
        requested(
            SLIDER,
            Action::SetValue,
            Some(ActionData::NumericValue(7.5)),
        ),
    )?;
    host.assert_refuses(
        views.slider,
        AccessibleAction::SetProgress(f64::NAN),
        AccessibleActionOutcome::UnusableArguments,
    )?;
    host.assert_refuses(
        views.slider,
        AccessibleAction::SetText("7".to_owned()),
        AccessibleActionOutcome::NotOffered,
    )?;
    host.assert_refuses(
        views.field,
        AccessibleAction::SetProgress(1.0),
        AccessibleActionOutcome::NotOffered,
    )?;
    Ok(())
}

#[test]
fn a_selection_in_utf16_units_selects_the_characters_that_cover_them() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.assert_requests(
        views.field,
        AccessibleAction::SetSelection(1..3),
        requested(
            FIELD,
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(selection(1, 2))),
        ),
    )?;
    host.assert_requests(
        views.field,
        AccessibleAction::SetSelection(Range { start: 4, end: 0 }),
        requested(
            FIELD,
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(selection(3, 0))),
        ),
    )?;
    host.assert_refuses(
        views.field,
        AccessibleAction::SetSelection(0..5),
        AccessibleActionOutcome::UnusableArguments,
    )?;
    host.assert_refuses(
        views.password,
        AccessibleAction::SetSelection(0..0),
        AccessibleActionOutcome::NotOffered,
    )?;
    Ok(())
}

#[test]
fn actions_a_node_does_not_offer_are_refused_without_a_request() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.assert_refuses(
        views.label,
        AccessibleAction::Click,
        AccessibleActionOutcome::NotOffered,
    )?;
    host.assert_refuses(
        views.heading,
        AccessibleAction::LongClick,
        AccessibleActionOutcome::NotOffered,
    )?;
    host.publish_first_tree(
        Fixture::new()
            .changed(BUTTON, accesskit::Node::set_disabled)
            .update(),
    )?;
    host.assert_refuses(
        views.button,
        AccessibleAction::Click,
        AccessibleActionOutcome::NotOffered,
    )?;
    let button = host.described(views.button)?;
    assert!(button.states.contains(&AccessibleState::Disabled));
    assert_eq!(
        button.actions,
        [AccessibleActionKind::AccessibilityFocus].into()
    );
    Ok(())
}

#[test]
fn accessibility_focus_moves_between_nodes_in_the_host_only() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    assert_eq!(
        host.perform(views.button, AccessibleAction::AccessibilityFocus)?,
        AccessibleActionOutcome::AccessibilityFocusMoved
    );
    assert_eq!(
        recorded.take(),
        [AccessibleChange::AccessibilityFocused(views.button)]
    );
    assert_eq!(
        host.perform(views.button, AccessibleAction::AccessibilityFocus)?,
        AccessibleActionOutcome::NotOffered
    );
    assert_eq!(
        host.perform(views.field, AccessibleAction::AccessibilityFocus)?,
        AccessibleActionOutcome::AccessibilityFocusMoved
    );
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::AccessibilityFocusCleared(views.button),
            AccessibleChange::AccessibilityFocused(views.field),
        ]
    );
    assert_eq!(
        host.focused_view(FocusKind::Accessibility)?,
        Some(views.field)
    );
    let field = host.described(views.field)?;
    assert!(
        field
            .states
            .contains(&AccessibleState::AccessibilityFocused)
    );
    assert!(
        field
            .actions
            .contains(&AccessibleActionKind::ClearAccessibilityFocus)
            && !field
                .actions
                .contains(&AccessibleActionKind::AccessibilityFocus)
    );
    assert_eq!(
        host.perform(views.button, AccessibleAction::ClearAccessibilityFocus)?,
        AccessibleActionOutcome::NotOffered
    );
    assert_eq!(
        host.perform(views.field, AccessibleAction::ClearAccessibilityFocus)?,
        AccessibleActionOutcome::AccessibilityFocusMoved
    );
    assert_eq!(
        recorded.take(),
        [AccessibleChange::AccessibilityFocusCleared(views.field)]
    );
    assert_eq!(host.focused_view(FocusKind::Accessibility)?, None);
    assert_eq!(host.requested_actions()?, []);
    Ok(())
}

#[test]
fn accessibility_focus_on_a_removed_node_is_dropped() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    assert_eq!(
        host.perform(views.check, AccessibleAction::AccessibilityFocus)?,
        AccessibleActionOutcome::AccessibilityFocusMoved
    );
    host.publish_first_tree(Fixture::new().without(CHECK).update())?;
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::AccessibilityFocused(views.check),
            AccessibleChange::ContentChanged(AccessibleView::Host),
        ]
    );
    assert_eq!(host.focused_view(FocusKind::Accessibility)?, None);
    assert_eq!(
        host.perform(views.check, AccessibleAction::AccessibilityFocus)?,
        AccessibleActionOutcome::UnknownView
    );
    Ok(())
}
