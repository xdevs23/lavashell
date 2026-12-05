// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod error;
pub mod model;
mod palette;
mod profile;
mod tag;
pub mod ui;

pub use error::Error;
pub use tag::Tag;

use lavashell::prelude::*;
use lavashell_example_support::{ExampleArguments, ThemeChoice, size_window};
use model::Demo;
use profile::Profile;

include!(concat!(env!("OUT_DIR"), "/copy.rs"));

pub const APP_ID: &str = "lavashell.materials";

#[derive(clap::Args, Clone, Copy)]
pub struct OutputArguments {
    #[arg(long)]
    fullscreen: bool,
    #[arg(long, value_enum, default_value_t = Profile::Srgb)]
    profile: Profile,
}

impl OutputArguments {
    pub fn demo(self, autoplay: bool, theme: ThemeChoice) -> Result<Demo, Error> {
        let demo = Demo::new(autoplay, theme)?;
        demo.request.set(self.profile.request());
        Ok(demo)
    }

    pub fn window(self, app: App, demo: &Demo) -> Result<App, Error> {
        crate::app(app, demo, None, self.fullscreen)
    }
}

pub fn build_app(
    example: &ExampleArguments,
    output: OutputArguments,
    autoplay: bool,
) -> Result<App, Error> {
    let demo = output.demo(autoplay, example.theme())?;
    output.window(observe_output(example.app()?, &demo), &demo)
}

#[must_use]
pub fn observe_output(app: App, demo: &Demo) -> App {
    let state = demo.clone();
    app.output_observer(move |_, info| state.output.set(Some(info)))
}

pub fn app(mut app: App, demo: &Demo, size: Option<Size>, fullscreen: bool) -> Result<App, Error> {
    let window = Window::new(copy(CopyKey::Title), APP_ID)
        .fullscreen(fullscreen)
        .output(demo.request.get());
    let window = size_window(window, size);
    let shown = demo.clone();
    app.window(window, move |u| ui::compose(u, &shown))?;
    Ok(app)
}
