// SPDX-License-Identifier: GPL-3.0-only
use crate::{Error, RenderCpuTimes, write_screenshot};
use lavashell::prelude::{Size, State};
use lavashell_example_support::{ExampleArguments, Theme};
use lavashell_music_player::music::Model;
use lavashell_music_player::{APP_ID, app};
use std::path::Path;

pub fn screenshot(
    example: &ExampleArguments,
    size: Option<Size>,
    path: &Path,
) -> Result<RenderCpuTimes, Error> {
    let theme = Theme::new(example.theme())?;
    let app = app(example.app()?, &State::new(Model::default()), &theme, size)?;
    write_screenshot(app, APP_ID, path)
}
