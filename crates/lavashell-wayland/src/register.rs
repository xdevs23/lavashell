// SPDX-License-Identifier: GPL-3.0-only
use crate::Wayland;
use lavashell_store::Store;

pub fn register(store: &mut Store) {
    lavashell_platform::add_display::<Wayland>(store);
}

#[cfg(test)]
mod tests;
