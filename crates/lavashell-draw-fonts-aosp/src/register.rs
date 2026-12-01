// SPDX-License-Identifier: GPL-3.0-only
use crate::matched_fonts::MatchedFonts;
use crate::ndk_matcher::NdkFontMatcher;
use lavashell_store::Store;
use std::sync::Arc;

pub fn register(store: &mut Store) {
    lavashell_draw_fonts::add_source(store, Arc::new(MatchedFonts::new(NdkFontMatcher)));
}
