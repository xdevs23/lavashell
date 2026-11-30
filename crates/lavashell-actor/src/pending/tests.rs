// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_items::{set, step};

#[test]
fn an_overwrite_moved_behind_other_items_leaves_one_waiting_item_per_key() {
    let mut pending = Pending::new(Fence::NamedKey);
    for value in [1.0, 2.0, 3.0] {
        pending.push(set(0, value));
        pending.push(set(1, value));
    }
    pending.push(step(1.0));
    pending.push(set(0, 4.0));
    assert_eq!(pending.items.len(), 3);
    assert_eq!(pending.take(), [set(1, 3.0), step(1.0), set(0, 4.0)]);
}
