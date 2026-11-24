// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn pieces(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn additional_more_keys_replace_the_markers_in_their_order() {
    assert_eq!(
        with_additional(pieces(&["a", "%", "b", "%"]), pieces(&["1", "2"])),
        pieces(&["a", "1", "b", "2"])
    );
}

#[test]
fn additional_more_keys_left_over_after_the_markers_come_last() {
    assert_eq!(
        with_additional(pieces(&["a", "%"]), pieces(&["1", "2"])),
        pieces(&["a", "1", "2"])
    );
}

#[test]
fn markers_left_over_after_the_additional_more_keys_drop_out() {
    assert_eq!(
        with_additional(pieces(&["%", "a", "%"]), pieces(&["1"])),
        pieces(&["1", "a"])
    );
}

#[test]
fn without_a_marker_the_additional_more_keys_come_first() {
    assert_eq!(
        with_additional(pieces(&["a", "b"]), pieces(&["1"])),
        pieces(&["1", "a", "b"])
    );
}
