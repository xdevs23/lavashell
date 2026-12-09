// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_build_script::{
    BuildScriptError, PackageVariable, output_directory, rerun_if_changed, run,
};
use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

const FONT_PACKAGE: PackageVariable = PackageVariable {
    name: "LAVASHELL_EXAMPLE_NODE_MODULES",
    package: "lavashell-example-assets",
};

const BODY_FONT: &str = "@fontsource-variable/dm-sans/files/dm-sans-latin-wght-normal.woff2";

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Script(#[from] BuildScriptError),
    #[error("cannot read {}", .path.display())]
    ReadFont { path: PathBuf, source: io::Error },
    #[error("cannot write {}", .path.display())]
    WriteFont { path: PathBuf, source: io::Error },
}

fn copy_font() -> Result<(), Error> {
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return Ok(());
    }
    FONT_PACKAGE.rerun_if_variable_changed();
    let source_path = FONT_PACKAGE.path()?.join(BODY_FONT);
    rerun_if_changed(&source_path)?;
    let bytes = fs::read(&source_path).map_err(|source| Error::ReadFont {
        path: source_path,
        source,
    })?;
    let target_path = output_directory()?.join("body.woff2");
    fs::write(&target_path, bytes).map_err(|source| Error::WriteFont {
        path: target_path,
        source,
    })
}

fn main() -> ExitCode {
    run(copy_font)
}
