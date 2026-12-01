// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::hash::{BuildHasher, RandomState};

#[test]
fn a_clone_equals_its_original_and_hashes_the_same() {
    let original = UniqueId::new();
    let clone = original.clone();
    let hasher = RandomState::new();
    assert_eq!(hasher.hash_one(&clone), hasher.hash_one(&original));
    assert_eq!(clone, original);
}

#[test]
fn two_live_ids_differ() {
    assert_ne!(UniqueId::new(), UniqueId::new());
}
