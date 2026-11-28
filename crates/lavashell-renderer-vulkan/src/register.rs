// SPDX-License-Identifier: GPL-3.0-only
use crate::native_display::NativeDisplayRenderer;
use lavashell_platform::NativeDisplay;
use lavashell_store::{ContenderRank, Store};
use std::sync::Arc;

pub fn register(store: &mut Store) {
    lavashell_renderer::add_renderer::<NativeDisplay>(
        store,
        env!("CARGO_PKG_NAME"),
        ContenderRank::Standard,
        Arc::new(NativeDisplayRenderer),
    );
}

#[cfg(test)]
mod tests;
