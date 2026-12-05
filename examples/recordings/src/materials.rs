// SPDX-License-Identifier: GPL-3.0-only
use crate::{Error, RenderCpuTimes, write_screenshot};
use lavashell_example_support::ExampleArguments;
use lavashell_materials_example::{APP_ID, OutputArguments};
use std::path::Path;

pub fn screenshot(
    example: &ExampleArguments,
    output: OutputArguments,
    path: &Path,
) -> Result<RenderCpuTimes, Error> {
    let demo = output.demo(false, example.theme())?;
    let app = output.window(example.app()?, &demo)?;
    write_screenshot(app, APP_ID, path)
}
