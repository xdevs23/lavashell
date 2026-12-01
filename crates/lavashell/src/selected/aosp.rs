// SPDX-License-Identifier: GPL-3.0-only
pub use lavashell_aosp as aosp;

use crate::RunError;
use crate::registered::registered_store;
use lavashell_aosp::{AospSetup, HostLink};
use lavashell_draw_fonts::SystemFonts;
use lavashell_runtime::App;
use std::path::PathBuf;
use std::sync::Arc;

pub type Platform = lavashell_aosp::Aosp;

pub fn run(app: App, link: HostLink, cache_directory: Option<PathBuf>) -> Result<(), RunError> {
    let mut store = registered_store();
    lavashell_draw_fonts::add_source(&mut store, link.drawn_font_families());
    let system_fonts = SystemFonts::registered_in(&store);
    let registered = Arc::new(store);
    lavashell_runtime::run::<Platform>(
        app,
        system_fonts,
        AospSetup {
            link,
            registered,
            cache_directory,
        },
    )
}
