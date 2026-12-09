// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BUTTON, CHECK, FIELD, FIELD_TEXT, Fixture, GROUP, LABEL, LIST, Published, ROOT, RUN, Reading,
    TestError, bounded, published, reading, selection, text_run,
};
use crate::accessibility::{AccessibleChange, AccessibleView, FocusKind};
use accesskit::{NodeId, Role};
use std::ops::Range;

const ADDED: NodeId = NodeId(13);
const FIRST_ITEM: NodeId = NodeId(14);
const SECOND_ITEM: NodeId = NodeId(15);

fn scrolled_list(offset: f64) -> Fixture {
    let item = |label: &str, top: f64| {
        let mut item = bounded(Role::ListItem, (0.0, top - offset, 4.0, top + 1.0 - offset));
        item.set_label(label);
        item
    };
    Fixture::new()
        .changed(LIST, |list| {
            list.set_children(vec![FIRST_ITEM, SECOND_ITEM]);
            list.set_scroll_y(offset);
        })
        .with(FIRST_ITEM, item("First", 5.0))
        .with(SECOND_ITEM, item("Second", 6.0))
}

#[test]
fn a_changed_node_reports_its_content_and_only_its_content() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(recorded.take(), []);
    host.publish_first_tree(
        Fixture::new()
            .changed(BUTTON, |button| button.set_label("Post"))
            .changed(LABEL, |label| label.set_value("Done"))
            .update(),
    )?;
    let mut changed = [views.button, views.label];
    changed.sort_unstable();
    assert_eq!(
        recorded.take(),
        changed.map(AccessibleChange::ContentChanged)
    );
    let button = host.described(views.button)?;
    assert_eq!(button.content_description.as_deref(), Some("Post"));
    Ok(())
}

#[test]
fn added_and_removed_nodes_report_the_content_of_their_exposed_parent() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    let added = bounded(Role::Button, (6.0, 7.0, 8.0, 8.0));
    host.publish_first_tree(
        Fixture::new()
            .changed(GROUP, |group| group.set_children(vec![LABEL, CHECK, ADDED]))
            .with(ADDED, added)
            .update(),
    )?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    let children = host.described(AccessibleView::Host)?.children;
    assert_eq!(children.len(), 11);
    let Some(&added_view) = children.last() else {
        return Err(TestError::AccessibleChildren(children));
    };
    host.publish_first_tree(Fixture::new().without(CHECK).update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    assert_eq!(host.node(added_view)?, None);
    assert_eq!(host.node(views.check)?, None);
    assert_eq!(host.described(AccessibleView::Host)?.children.len(), 9);
    Ok(())
}

#[test]
fn changed_descendants_of_a_changed_node_are_reported_only_by_that_node() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    host.publish_first_tree(scrolled_list(0.0).update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(views.list)]
    );
    host.publish_first_tree(scrolled_list(0.5).update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(views.list)]
    );
    let mut items = host.described(views.list)?.children;
    items.sort_unstable();
    host.publish_first_tree(
        scrolled_list(0.5)
            .changed(FIRST_ITEM, |item| item.set_label("Top"))
            .changed(SECOND_ITEM, |item| item.set_label("Bottom"))
            .update(),
    )?;
    assert_eq!(
        recorded.take(),
        items
            .into_iter()
            .map(AccessibleChange::ContentChanged)
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn a_changed_live_region_reports_its_own_content_inside_a_changed_ancestor() -> Result<(), TestError>
{
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    let added = bounded(Role::Button, (6.0, 7.0, 8.0, 8.0));
    host.publish_first_tree(
        Fixture::new()
            .changed(GROUP, |group| group.set_children(vec![LABEL, CHECK, ADDED]))
            .changed(LABEL, |label| label.set_value("Done"))
            .with(ADDED, added)
            .update(),
    )?;
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::ContentChanged(AccessibleView::Host),
            AccessibleChange::ContentChanged(views.label),
        ]
    );
    Ok(())
}

#[test]
fn edited_field_text_reports_the_replaced_utf16_range() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    let edited = "a🙂xyb";
    host.publish_first_tree(
        Fixture::new()
            .changed(FIELD, |field| field.set_value(edited))
            .changed(RUN, |run| *run = text_run(edited, vec![1, 4, 1, 1, 1]))
            .update(),
    )?;
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::ContentChanged(views.field),
            AccessibleChange::TextChanged {
                view: views.field,
                before: FIELD_TEXT.to_owned(),
                text: edited.to_owned(),
                utf16_start: 3,
                utf16_removed: 0,
                utf16_added: 2,
            },
        ]
    );
    host.publish_first_tree(
        Fixture::new()
            .changed(FIELD, |field| field.set_value("b"))
            .changed(RUN, |run| *run = text_run("b", vec![1]))
            .changed(FIELD, |field| field.set_text_selection(selection(0, 0)))
            .update(),
    )?;
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::ContentChanged(views.field),
            AccessibleChange::TextChanged {
                view: views.field,
                before: edited.to_owned(),
                text: "b".to_owned(),
                utf16_start: 0,
                utf16_removed: 5,
                utf16_added: 0,
            },
            AccessibleChange::SelectionChanged {
                view: views.field,
                text: "b".to_owned(),
                utf16_selection: 0..0,
            },
        ]
    );
    Ok(())
}

#[test]
fn a_moved_field_selection_reports_the_new_selection_in_utf16_units() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    host.publish_first_tree(
        Fixture::new()
            .changed(FIELD, |field| field.set_text_selection(selection(3, 1)))
            .update(),
    )?;
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::ContentChanged(views.field),
            AccessibleChange::SelectionChanged {
                view: views.field,
                text: FIELD_TEXT.to_owned(),
                utf16_selection: Range { start: 4, end: 1 },
            },
        ]
    );
    Ok(())
}

#[test]
fn input_focus_moves_only_while_the_window_is_focused() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    host.publish_first_tree(Fixture::new().focused_on(FIELD).update())?;
    assert_eq!(recorded.take(), []);
    assert_eq!(host.focused_view(FocusKind::Input)?, None);
    host.focus_window(true)?;
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::ContentChanged(views.field),
            AccessibleChange::Focused(views.field),
        ]
    );
    assert_eq!(host.focused_view(FocusKind::Input)?, Some(views.field));
    host.publish_first_tree(Fixture::new().focused_on(BUTTON).update())?;
    let mut changed = [views.button, views.field];
    changed.sort_unstable();
    let mut expected = changed.map(AccessibleChange::ContentChanged).to_vec();
    expected.push(AccessibleChange::Focused(views.button));
    assert_eq!(recorded.take(), expected);
    host.publish_first_tree(Fixture::new().focused_on(ROOT).update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    assert_eq!(host.focused_view(FocusKind::Input)?, None);
    host.publish_first_tree(Fixture::new().focused_on(FIELD).update())?;
    host.focus_window(false)?;
    assert_eq!(host.focused_view(FocusKind::Input)?, None);
    Ok(())
}

#[test]
fn a_window_focused_before_the_first_tree_focuses_its_focused_node() -> Result<(), TestError> {
    let Reading { mut host, recorded } = reading()?;
    host.focus_window(true)?;
    host.publish_first_tree(Fixture::new().focused_on(FIELD).update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    let views = host.fixture_views()?;
    assert_eq!(host.focused_view(FocusKind::Input)?, Some(views.field));
    Ok(())
}
