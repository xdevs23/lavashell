// SPDX-License-Identifier: GPL-3.0-only
pub use lavashell_wayland as wayland;

use crate::RunError;
use lavashell_runtime::App;
use lavashell_store::Store;

#[path = "linux/display_with_renderer.rs"]
mod display_with_renderer;
#[cfg(test)]
#[path = "linux/stand_in_display.rs"]
mod stand_in_display;

type Display = display_with_renderer::DisplayWithRenderer<lavashell_wayland::Wayland>;

#[cfg_attr(feature = "desktop", path = "linux/desktop.rs")]
#[cfg_attr(not(feature = "desktop"), path = "linux/display_only.rs")]
mod platform;

pub use platform::Platform;

include!(concat!(env!("OUT_DIR"), "/registrations.rs"));

pub fn run(app: App) -> Result<(), RunError> {
    let mut store = Store::default();
    register_all(&mut store);
    lavashell_runtime::run::<Platform>(app, store)
}
