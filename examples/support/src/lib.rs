// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod arguments;
mod breakpoint;
mod cover;
mod error;
mod frame_log;
mod next_steps;
mod palette;
mod report;
mod samples;
#[cfg(test)]
mod test_error;
mod theme;
mod touch_target;
mod whole_number;

pub use arguments::{ExampleArguments, SizeArguments, parse_number};
pub use breakpoint::{Breakpoint, Layout};
pub use cover::cover;
pub use error::Error;
pub use frame_log::{FrameLog, run, run_observed};
pub use lavashell_lucide as lucide;
pub use next_steps::{ExampleError, ExampleStep};
pub use palette::{TEAL_PALETTE, TealPalette, body_text, provide_teal_styles};
pub use report::{exit_code, report, report_failure};
pub use samples::{HARBOR_LIGHTS, SampleTrack, UNDERTOW};
pub use theme::{Theme, ThemeChoice, ThemeSwitchColors};
pub use touch_target::touch_icon_button;
pub use whole_number::whole_number_at_or_above;

use lavashell::prelude::*;
use std::path::PathBuf;

pub const BODY: &str = "body";
pub const DISPLAY: &str = "display";
pub const MONO: &str = "mono";

pub fn icon(encoded: &'static lucide::EncodedIcon) -> Result<&'static Icon, Error> {
    encoded.icon().map_err(Error::Icon)
}

#[must_use]
pub fn size_window(window: Window, size: Option<Size>) -> Window {
    match size {
        Some(size) => window.size(size.width, size.height),
        None => window,
    }
}

pub fn default_app() -> Result<App, Error> {
    let fonts = ExampleFonts::locate()?;
    Ok(App::new().fonts(move |registered| fonts.register(registered)))
}

pub const FONT_DIRECTORY: &str = "LAVASHELL_EXAMPLE_NODE_MODULES";

pub struct ExampleFonts(Vec<(&'static str, PathBuf)>);

impl ExampleFonts {
    pub fn locate() -> Result<Self, Error> {
        let dependencies = std::env::var_os(FONT_DIRECTORY)
            .map(PathBuf::from)
            .ok_or(Error::FontDirectory)?;
        Ok(Self(
            [
                (BODY, "dm-sans"),
                (DISPLAY, "manrope"),
                (MONO, "jetbrains-mono"),
            ]
            .map(|(alias, family)| {
                let file =
                    format!("@fontsource-variable/{family}/files/{family}-latin-wght-normal.woff2");
                (alias, dependencies.join(file))
            })
            .to_vec(),
        ))
    }

    pub fn register(self, fonts: Fonts) -> Result<Fonts, FontRegistrationError> {
        (self.0.into_iter()).try_fold(fonts, |fonts, (alias, file)| fonts.file(alias, file))
    }
}

#[cfg(test)]
mod tests;
