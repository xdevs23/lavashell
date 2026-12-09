// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn ids_count_up_from_zero() {
    let mut ids = IdCounter::default();
    assert_eq!(ids.next_id(), Ok(0));
    assert_eq!(ids.next_id(), Ok(1));
}

#[test]
fn the_first_id_issued_on_creation_is_zero_and_the_counter_goes_on_after_it() {
    let (first, mut ids) = IdCounter::issue_first();
    assert_eq!(first, 0);
    assert_eq!(ids.next_id(), Ok(1));
}

#[test]
fn the_largest_id_is_the_last_one_handed_out() {
    let mut ids = IdCounter {
        last: Some(u64::MAX - 1),
    };
    assert_eq!(ids.next_id(), Ok(u64::MAX));
    assert_eq!(ids.next_id(), Err(IdsExhausted));
    assert_eq!(ids.next_id(), Err(IdsExhausted));
}

#[test]
fn a_counter_made_after_an_id_hands_out_the_next_one_first() {
    let mut ids = IdCounter::after(7);
    assert_eq!(ids.next_id(), Ok(8));
    assert_eq!(ids.next_id(), Ok(9));
}
