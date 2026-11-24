// SPDX-License-Identifier: GPL-3.0-only
use crate::RunError;
use lavashell_runtime::App;
use lavashell_store::Store;

#[cfg(all(test, feature = "desktop"))]
#[path = "linux/stand_in_display.rs"]
mod stand_in_display;

type Display = lavashell_platform::RegisteredDisplay;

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
