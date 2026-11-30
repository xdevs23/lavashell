// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::{FaceStyle, FontSet, SystemFonts};
use lavashell_store::Store;
use std::collections::BTreeMap;

include!(concat!(env!("OUT_DIR"), "/registrations.rs"));

pub(crate) fn registered_store() -> Store {
    let mut store = Store::default();
    register_all(&mut store);
    store
}

fn system_fonts() -> SystemFonts {
    SystemFonts::registered_in(&registered_store())
}

#[test]
fn text_in_the_default_family_resolves_to_a_face_through_the_registered_provider() {
    let fonts = FontSet::new(BTreeMap::new(), system_fonts());
    let fallback = fonts.fallback(&[], FaceStyle::default());
    assert_eq!((fallback.found.len(), fallback.failures.len()), (1, 0));
}
