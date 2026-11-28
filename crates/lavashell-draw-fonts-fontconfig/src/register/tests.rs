// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw_fonts::{FaceStyle, FontSet, SystemFonts};
use std::collections::BTreeMap;

#[test]
fn register_lets_a_font_set_find_the_default_family() {
    let mut store = Store::default();
    register(&mut store);
    let fonts = FontSet::new(BTreeMap::new(), SystemFonts::registered_in(&store));
    let fallback = fonts.fallback(&[], FaceStyle::default());
    assert_eq!((fallback.found.len(), fallback.failures.len()), (1, 0));
}
