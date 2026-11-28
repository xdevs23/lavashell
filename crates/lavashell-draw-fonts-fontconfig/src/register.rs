// SPDX-License-Identifier: GPL-3.0-only
use crate::listing::FontconfigFonts;
use lavashell_store::Store;
use std::sync::Arc;

pub fn register(store: &mut Store) {
    lavashell_draw_fonts::add_source(store, Arc::new(FontconfigFonts));
}

#[cfg(test)]
mod tests;
