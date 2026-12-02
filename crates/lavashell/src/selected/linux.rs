// SPDX-License-Identifier: GPL-3.0-only
use crate::RunError;
use crate::registered::registered_store;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_runtime::App;
use std::convert;

#[path = "linux/environment_locales.rs"]
mod environment_locales;

type Display = environment_locales::WithEnvironmentLocales<lavashell_platform::RegisteredDisplay>;

#[cfg_attr(feature = "desktop", path = "linux/desktop.rs")]
#[cfg_attr(not(feature = "desktop"), path = "linux/display_only.rs")]
mod platform;

pub use platform::Platform;

pub fn run(app: App) -> Result<(), RunError> {
    lavashell_runtime::run::<Platform>(app, registered_store(), convert::identity).map_err(RunError)
}

impl NamesNextStep for RunError {
    fn next_step(&self) -> NextStep {
        self.0.next_step()
    }
}
