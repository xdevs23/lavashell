// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::{env, fs, io};

use lavashell_build_script::{BuildScriptError, run, write_code};
use lavashell_lucide_generator::{GenerateError, icons_code};
use proc_macro2::TokenStream;
use thiserror::Error;

#[derive(Debug, Error)]
enum CommandError {
    #[error(
        "pass the directory of the icons and the Rust file to write: ICONS_DIRECTORY OUTPUT_FILE"
    )]
    Usage,
    #[error("{} names no file to write the icons into", .0.display())]
    OutputNotFile(PathBuf),
    #[error(transparent)]
    Generate(#[from] GenerateError),
    #[error(transparent)]
    Write(#[from] BuildScriptError),
    #[error("cannot move the written icons into {}", .file.display())]
    Replace { file: PathBuf, source: io::Error },
    #[error("cannot remove {} after writing failed: {removal}", .staging.display())]
    StagingLeft {
        staging: PathBuf,
        removal: io::Error,
        source: Box<CommandError>,
    },
}

fn main() -> ExitCode {
    run(generate)
}

fn generate() -> Result<(), CommandError> {
    let mut arguments = env::args_os().skip(1);
    let (Some(icons), Some(output), None) = (arguments.next(), arguments.next(), arguments.next())
    else {
        return Err(CommandError::Usage);
    };
    let code = icons_code(&PathBuf::from(icons))?;
    replace_with_code(Path::new(&output), code)
}

fn replace_with_code(output: &Path, code: TokenStream) -> Result<(), CommandError> {
    let staging = staging_file(output)?;
    write_code(staging.clone(), code)
        .map_err(CommandError::Write)
        .and_then(|()| {
            fs::rename(&staging, output).map_err(|source| CommandError::Replace {
                file: output.to_owned(),
                source,
            })
        })
        .map_err(|failure| match fs::remove_file(&staging) {
            Ok(()) => failure,
            Err(removal) if removal.kind() == io::ErrorKind::NotFound => failure,
            Err(removal) => CommandError::StagingLeft {
                staging,
                removal,
                source: Box::new(failure),
            },
        })
}

fn staging_file(output: &Path) -> Result<PathBuf, CommandError> {
    let name = output
        .file_name()
        .ok_or_else(|| CommandError::OutputNotFile(output.to_owned()))?;
    let mut staging = OsString::from(".");
    staging.push(name);
    staging.push(format!(".{}.tmp", process::id()));
    Ok(output.with_file_name(staging))
}
