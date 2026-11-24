// SPDX-License-Identifier: GPL-3.0-only
use crate::native_display::NativeDisplayRenderer;
use lavashell_store::Store;
use std::sync::Arc;

pub fn register(store: &mut Store) {
    lavashell_renderer::add_renderer(store, Arc::new(NativeDisplayRenderer));
}

#[cfg(test)]
mod tests;
