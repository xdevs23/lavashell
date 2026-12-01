// SPDX-License-Identifier: GPL-3.0-only
use crate::mouse::MouseSource;
use crate::title_bar_actions::TitleBarActionsSource;
use lavashell_store::Store;
use std::sync::Arc;

pub fn register(store: &mut Store) {
    lavashell_desktop_settings::add_source(store, Arc::new(MouseSource));
    lavashell_desktop_settings::add_source(store, Arc::new(TitleBarActionsSource));
}

#[cfg(test)]
mod tests;
