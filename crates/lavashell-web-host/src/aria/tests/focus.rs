// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_focus_is_shown_only_while_the_window_is_focused() {
    let mut mirror = mirrored();
    assert_eq!(
        mirror.change_window_focus(true),
        [AriaMutation::SetFocus(Some(SLIDER))]
    );
    assert_eq!(
        mirror.publish(update(Vec::new(), HEADING)),
        [AriaMutation::SetFocus(Some(HEADING))]
    );
    assert_eq!(mirror.publish(update(Vec::new(), HEADING)), []);
    assert_eq!(
        mirror.change_window_focus(false),
        [AriaMutation::SetFocus(None)]
    );
}

#[test]
fn a_window_focused_before_the_first_tree_shows_its_focus() {
    let mut mirror = AriaMirror::default();
    assert_eq!(mirror.change_window_focus(true), []);
    let mut expected = created_tree();
    expected.push(AriaMutation::SetFocus(Some(SLIDER)));
    assert_eq!(mirror.publish(first_update(SLIDER)), expected);
}
