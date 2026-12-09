// SPDX-License-Identifier: GPL-3.0-only
use super::{Fixture, HEADING, LIST, Published, ROW, TestError, published, text_run};
use crate::accessibility::{
    AccessibleActionKind, AccessibleNode, AccessibleState, AccessibleView, LiveRegion, NodeClass,
    RangeValue,
};
use crate::window_rect::WindowRect;
use accesskit::{Action, NodeId, Orientation, Role};
use lavashell_core::prelude::PxExt;
use std::collections::BTreeSet;

const HEADING_RUN: NodeId = NodeId(13);

fn states<const N: usize>(states: [AccessibleState; N]) -> BTreeSet<AccessibleState> {
    states.into()
}

fn actions<const N: usize>(actions: [AccessibleActionKind; N]) -> BTreeSet<AccessibleActionKind> {
    actions.into()
}

fn window_rect(left: i32, top: i32, right: i32, bottom: i32) -> WindowRect {
    WindowRect {
        left: left.px(),
        top: top.px(),
        right: right.px(),
        bottom: bottom.px(),
    }
}

#[test]
fn the_host_view_is_the_root_and_lists_exposed_descendants_in_tree_order() -> Result<(), TestError>
{
    let Published {
        mut host, views, ..
    } = published()?;
    let root = host.described(AccessibleView::Host)?;
    let expected = AccessibleNode {
        view: AccessibleView::Host,
        parent: None,
        children: vec![
            views.button,
            views.field,
            views.slider,
            views.list,
            views.row,
            views.menu,
            views.heading,
            views.password,
            views.label,
            views.check,
        ],
        bounds: Some(window_rect(0, 0, 16, 16)),
        class: NodeClass::ViewGroup,
        text: None,
        content_description: Some("app".to_owned()),
        hint: None,
        states: states([]),
        actions: actions([AccessibleActionKind::AccessibilityFocus]),
        utf16_selection: None,
        range: None,
        live_region: LiveRegion::Off,
    };
    assert_eq!(root, expected);
    let virtual_views = BTreeSet::from_iter(root.children.iter().copied());
    assert_eq!(virtual_views.len(), root.children.len());
    assert!(!virtual_views.contains(&AccessibleView::Host));
    Ok(())
}

#[test]
fn a_button_offers_its_actions_and_takes_its_label_as_content_description() -> Result<(), TestError>
{
    let Published {
        mut host, views, ..
    } = published()?;
    let button = host.described(views.button)?;
    assert_eq!(
        (button.view, button.parent, button.children.len()),
        (views.button, Some(AccessibleView::Host), 0)
    );
    assert_eq!(button.class, NodeClass::Button);
    assert_eq!(
        (button.text, button.content_description),
        (None, Some("Send".to_owned()))
    );
    assert_eq!(button.states, states([AccessibleState::Focusable]));
    assert_eq!(
        button.actions,
        actions([
            AccessibleActionKind::Click,
            AccessibleActionKind::LongClick,
            AccessibleActionKind::Focus,
            AccessibleActionKind::AccessibilityFocus,
            AccessibleActionKind::ShowOnScreen,
        ])
    );
    Ok(())
}

#[test]
fn a_text_field_shows_its_text_and_its_selection_in_utf16_units() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let field = host.described(views.field)?;
    assert_eq!(field.class, NodeClass::EditText);
    assert_eq!(field.text.as_deref(), Some(super::FIELD_TEXT));
    assert_eq!(field.utf16_selection, Some(1..3));
    assert_eq!(field.children, []);
    assert_eq!(
        field.states,
        states([AccessibleState::Focusable, AccessibleState::Editable])
    );
    assert_eq!(
        field.actions,
        actions([
            AccessibleActionKind::Focus,
            AccessibleActionKind::AccessibilityFocus,
            AccessibleActionKind::SetText,
            AccessibleActionKind::SetSelection,
        ])
    );
    Ok(())
}

#[test]
fn an_empty_password_field_shows_its_placeholder_as_hint() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let password = host.described(views.password)?;
    assert_eq!(password.class, NodeClass::EditText);
    assert_eq!(
        (password.text.as_deref(), password.hint.as_deref()),
        (Some(""), Some("Secret"))
    );
    assert_eq!(
        password.states,
        states([AccessibleState::Editable, AccessibleState::Password])
    );
    assert_eq!(password.utf16_selection, None);
    Ok(())
}

#[test]
fn a_slider_reports_its_range_and_offers_to_set_progress() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let slider = host.described(views.slider)?;
    assert_eq!(slider.class, NodeClass::SeekBar);
    let range = RangeValue {
        min: 0.0,
        max: 10.0,
        current: 4.0,
    };
    assert_eq!(slider.range, Some(range));
    assert_eq!(slider.content_description.as_deref(), Some("Volume"));
    assert_eq!(
        slider.actions,
        actions([
            AccessibleActionKind::AccessibilityFocus,
            AccessibleActionKind::SetProgress,
        ])
    );
    Ok(())
}

#[test]
fn a_label_inside_an_excluded_container_belongs_to_the_host_and_reads_its_value()
-> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let label = host.described(views.label)?;
    assert_eq!(label.parent, Some(AccessibleView::Host));
    assert_eq!(label.class, NodeClass::TextView);
    assert_eq!(
        (label.text.as_deref(), label.content_description),
        (Some("Ready"), None)
    );
    assert_eq!(label.live_region, LiveRegion::Polite);
    assert_eq!(label.bounds, Some(window_rect(0, 14, 8, 16)));
    Ok(())
}

#[test]
fn roles_with_state_map_to_checkable_headings_and_expandable_spinners() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let check = host.described(views.check)?;
    assert_eq!(check.class, NodeClass::CheckBox);
    assert_eq!(
        check.states,
        states([AccessibleState::Checkable, AccessibleState::Checked])
    );
    let heading = host.described(views.heading)?;
    assert_eq!(heading.states, states([AccessibleState::Heading]));
    assert_eq!(heading.content_description.as_deref(), Some("Title"));
    let menu = host.described(views.menu)?;
    assert_eq!(menu.class, NodeClass::Spinner);
    assert_eq!(
        menu.actions,
        actions([
            AccessibleActionKind::AccessibilityFocus,
            AccessibleActionKind::Expand,
        ])
    );
    Ok(())
}

#[test]
fn a_scroll_view_scrolls_along_its_orientation_or_else_along_the_axis_it_supports()
-> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let scrolling = actions([
        AccessibleActionKind::AccessibilityFocus,
        AccessibleActionKind::ScrollForward,
        AccessibleActionKind::ScrollBackward,
    ]);
    let list = host.described(views.list)?;
    let row = host.described(views.row)?;
    assert_eq!(
        (list.class, row.class),
        (NodeClass::ScrollView, NodeClass::HorizontalScrollView)
    );
    assert_eq!((&list.actions, &row.actions), (&scrolling, &scrolling));
    host.publish_first_tree(
        Fixture::new()
            .changed(LIST, |list| list.set_orientation(Orientation::Horizontal))
            .changed(ROW, |row| row.set_orientation(Orientation::Vertical))
            .update(),
    )?;
    let list = host.described(views.list)?;
    let row = host.described(views.row)?;
    assert_eq!(
        (list.class, row.class),
        (NodeClass::ScrollView, NodeClass::HorizontalScrollView)
    );
    assert_eq!((&list.actions, &row.actions), (&scrolling, &scrolling));
    host.publish_first_tree(
        Fixture::new()
            .changed(LIST, |list| {
                list.set_orientation(Orientation::Horizontal);
                list.add_action(Action::ScrollLeft);
                list.add_action(Action::ScrollRight);
            })
            .update(),
    )?;
    let turned = host.described(views.list)?;
    assert_eq!(turned.class, NodeClass::HorizontalScrollView);
    assert_eq!(turned.actions, scrolling);
    Ok(())
}

#[test]
fn a_node_whose_only_children_are_text_runs_is_not_a_view_group() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    host.publish_first_tree(
        Fixture::new()
            .changed(HEADING, |heading| {
                heading.set_role(Role::Code);
                heading.set_children(vec![HEADING_RUN]);
            })
            .with(HEADING_RUN, text_run("Title", vec![1; 5]))
            .update(),
    )?;
    let heading = host.described(views.heading)?;
    assert_eq!((heading.class, heading.children), (NodeClass::View, vec![]));
    Ok(())
}

#[test]
fn a_virtual_view_the_host_never_issued_has_no_node() -> Result<(), TestError> {
    let Published { mut host, .. } = published()?;
    assert_eq!(host.node(AccessibleView::Virtual(i32::MAX))?, None);
    Ok(())
}

#[test]
fn bounds_of_a_node_map_to_the_window_pixels_that_show_it() -> Result<(), TestError> {
    let Published {
        mut host, views, ..
    } = published()?;
    let button = host.described(views.button)?;
    assert_eq!(button.bounds, Some(window_rect(2, 2, 6, 4)));
    Ok(())
}
