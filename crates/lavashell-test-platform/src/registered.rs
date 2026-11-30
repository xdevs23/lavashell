// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::SystemFonts;
use lavashell_store::Store;

include!(concat!(env!("OUT_DIR"), "/registrations.rs"));

pub(crate) fn registered_store() -> Store {
    let mut store = Store::default();
    register_all(&mut store);
    store
}

#[must_use]
pub fn system_fonts() -> SystemFonts {
    SystemFonts::registered_in(&registered_store())
}

#[cfg(test)]
mod tests;
