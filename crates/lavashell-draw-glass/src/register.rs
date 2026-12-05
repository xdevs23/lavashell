// SPDX-License-Identifier: GPL-3.0-only
use crate::outline::OutlineLens;
use crate::rounded::RoundedLens;
use crate::union::UnionLens;
use lavashell_draw::register_program;
use lavashell_store::Store;

pub fn register(store: &mut Store) {
    register_program::<RoundedLens>(
        store,
        concat!(
            include_str!("field.wgsl"),
            include_str!("optics.wgsl"),
            include_str!("rounded.wgsl"),
        ),
    );
    register_program::<UnionLens>(
        store,
        concat!(
            include_str!("field.wgsl"),
            include_str!("optics.wgsl"),
            include_str!("union.wgsl"),
        ),
    );
    register_program::<OutlineLens>(
        store,
        concat!(
            include_str!("field.wgsl"),
            include_str!("optics.wgsl"),
            include_str!("outline.wgsl"),
        ),
    );
}
