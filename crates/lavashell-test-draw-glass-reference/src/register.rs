// SPDX-License-Identifier: GPL-3.0-only
use crate::outline::refract_through_outline;
use crate::rounded::refract_through_rounded_box;
use crate::union::refract_through_box_union;
use lavashell_draw_glass::{OutlineLens, RoundedLens, UnionLens};
use lavashell_store::Store;
use lavashell_test_draw_reference_programs::register_reference_program;

pub fn register(store: &mut Store) {
    register_reference_program::<RoundedLens>(store, refract_through_rounded_box);
    register_reference_program::<UnionLens>(store, refract_through_box_union);
    register_reference_program::<OutlineLens>(store, refract_through_outline);
}
