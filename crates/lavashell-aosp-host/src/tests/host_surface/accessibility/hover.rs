// SPDX-License-Identifier: GPL-3.0-only
use super::{CHECK, Fixture, Published, TestError, at, published};
use crate::accessibility::{AccessibleChange, AccessibleView};

#[test]
fn exploring_by_touch_enters_and_exits_the_views_under_the_finger() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    assert_eq!(host.explore(Some(at(4.0, 3.0)))?, Some(views.button));
    assert_eq!(
        recorded.take(),
        [AccessibleChange::HoverEntered(views.button)]
    );
    assert_eq!(host.explore(Some(at(5.0, 3.5)))?, Some(views.button));
    assert_eq!(recorded.take(), []);
    assert_eq!(host.explore(Some(at(8.0, 7.0)))?, Some(views.field));
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::HoverExited(views.button),
            AccessibleChange::HoverEntered(views.field),
        ]
    );
    assert_eq!(host.explore(Some(at(2.0, 15.0)))?, Some(views.label));
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::HoverExited(views.field),
            AccessibleChange::HoverEntered(views.label),
        ]
    );
    assert_eq!(host.explore(None)?, None);
    assert_eq!(
        recorded.take(),
        [AccessibleChange::HoverExited(views.label)]
    );
    assert_eq!(host.explore(None)?, None);
    assert_eq!(recorded.take(), []);
    Ok(())
}

#[test]
fn touching_only_the_root_or_outside_the_window_hovers_no_virtual_view() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    assert_eq!(host.explore(Some(at(4.0, 3.0)))?, Some(views.button));
    assert_eq!(host.explore(Some(at(14.0, 3.0)))?, None);
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::HoverEntered(views.button),
            AccessibleChange::HoverExited(views.button),
        ]
    );
    assert_eq!(host.explore(Some(at(100.0, 100.0)))?, None);
    assert_eq!(recorded.take(), []);
    Ok(())
}

#[test]
fn a_hovered_view_that_is_removed_is_no_longer_exited() -> Result<(), TestError> {
    let Published {
        mut host,
        recorded,
        views,
    } = published()?;
    assert_eq!(host.explore(Some(at(10.0, 15.0)))?, Some(views.check));
    host.publish_first_tree(Fixture::new().without(CHECK).update())?;
    assert_eq!(host.explore(None)?, None);
    assert_eq!(
        recorded.take(),
        [
            AccessibleChange::HoverEntered(views.check),
            AccessibleChange::ContentChanged(AccessibleView::Host),
        ]
    );
    Ok(())
}
