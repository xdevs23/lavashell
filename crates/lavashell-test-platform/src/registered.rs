// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::SystemFonts;
use lavashell_store::Store;

include!(concat!(env!("OUT_DIR"), "/registrations.rs"));

#[must_use]
pub fn system_fonts() -> SystemFonts {
    let mut store = Store::default();
    register_all(&mut store);
    SystemFonts::registered_in(&store)
}

#[cfg(test)]
mod tests;
