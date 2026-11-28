// SPDX-License-Identifier: GPL-3.0-only
use crate::RunError;
use crate::registered::registered_store;
use lavashell_draw_fonts::SystemFonts;
use lavashell_runtime::App;

type Display = lavashell_platform::RegisteredDisplay;

#[cfg_attr(feature = "desktop", path = "linux/desktop.rs")]
#[cfg_attr(not(feature = "desktop"), path = "linux/display_only.rs")]
mod platform;

pub use platform::Platform;

pub fn run(app: App) -> Result<(), RunError> {
    let store = registered_store();
    let system_fonts = SystemFonts::registered_in(&store);
    lavashell_runtime::run::<Platform>(app, system_fonts, store)
}
