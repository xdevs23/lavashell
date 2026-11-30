// SPDX-License-Identifier: GPL-3.0-only
use crate::outline::{OutlineLens, refract_through_outline};
use crate::rounded::{RoundedLens, refract_through_rounded_box};
use crate::union::{UnionLens, refract_through_box_union};
use lavashell_draw::{ProgramBodies, register_program};
use lavashell_store::Store;

pub fn register(store: &mut Store) {
    register_program(
        store,
        ProgramBodies::<RoundedLens> {
            wgsl: concat!(
                include_str!("field.wgsl"),
                include_str!("optics.wgsl"),
                include_str!("rounded.wgsl"),
            ),
            reference: refract_through_rounded_box,
        },
    );
    register_program(
        store,
        ProgramBodies::<UnionLens> {
            wgsl: concat!(
                include_str!("field.wgsl"),
                include_str!("optics.wgsl"),
                include_str!("union.wgsl"),
            ),
            reference: refract_through_box_union,
        },
    );
    register_program(
        store,
        ProgramBodies::<OutlineLens> {
            wgsl: concat!(
                include_str!("field.wgsl"),
                include_str!("optics.wgsl"),
                include_str!("outline.wgsl"),
            ),
            reference: refract_through_outline,
        },
    );
}
