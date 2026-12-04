// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::flag_set::tests::{Light, Lights};

#[test]
fn every_subset_has_its_own_slot_in_a_table() {
    let mut table = SubsetTable::<Lights, usize>::filled(0);
    for (written, subset) in Lights::subsets().enumerate() {
        table[subset] = written + 1;
    }
    for (written, subset) in Lights::subsets().enumerate() {
        assert_eq!(table[subset], written + 1, "{subset:?}");
    }
    assert_eq!(
        table[Lights::new([Light::Red, Light::Blue])],
        table[Lights::new([Light::Blue, Light::Red])]
    );
}

#[test]
fn filling_a_table_sets_the_slot_of_every_subset() {
    let mut table = SubsetTable::<Lights, u8>::filled(3);
    table[Lights::all()] = 9;
    table.fill(5);
    assert!(Lights::subsets().all(|subset| table[subset] == 5));
}
