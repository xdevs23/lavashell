// SPDX-License-Identifier: GPL-3.0-only
use crate::renderer_implementation::OffscreenVulkan;
use lavashell_store::Store;

pub fn register(store: &mut Store) {
    lavashell_renderer::add_renderer(store, Box::new(OffscreenVulkan));
}

#[cfg(test)]
mod tests;
