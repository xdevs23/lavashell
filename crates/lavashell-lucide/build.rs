// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use std::process::ExitCode;

use lavashell_build_script::{
    BuildScriptError, PackageVariable, output_directory, rerun_if_changed, run, write_code,
};
use lavashell_lucide_generator::{GenerateError, icons_code};
use thiserror::Error;

const LUCIDE: PackageVariable = PackageVariable {
    name: "LAVASHELL_LUCIDE",
    package: "the lucide-static package of this flake",
};

#[derive(Debug, Error)]
enum BuildError {
    #[error(transparent)]
    Script(#[from] BuildScriptError),
    #[error(transparent)]
    Generate(#[from] GenerateError),
}

fn main() -> ExitCode {
    run(generate)
}

fn generate() -> Result<(), BuildError> {
    LUCIDE.rerun_if_variable_changed();
    let icons = LUCIDE.path()?.join("icons");
    rerun_if_changed(&icons)?;
    let code = icons_code(&icons)?;
    Ok(write_code(output_directory()?.join("icons.rs"), code)?)
}
