// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::{Command, ExitCode};

const COMPILER_VARIABLE: &str = "RUSTC";

fn main() -> ExitCode {
    let Some(compiler) = std::env::var_os(COMPILER_VARIABLE) else {
        eprintln!("cargo sets {COMPILER_VARIABLE} for every build script, yet it is missing");
        return ExitCode::FAILURE;
    };
    let output = match Command::new(compiler).args(["--print", "sysroot"]).output() {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            eprintln!("rustc --print sysroot exited with {}", output.status);
            return ExitCode::FAILURE;
        }
        Err(error) => {
            eprintln!("rustc --print sysroot cannot be started: {error}");
            return ExitCode::FAILURE;
        }
    };
    let Ok(sysroot) = String::from_utf8(output.stdout) else {
        eprintln!("rustc --print sysroot printed a path that is not UTF-8");
        return ExitCode::FAILURE;
    };
    let libraries = PathBuf::from(sysroot.trim_end()).join("lib");
    println!("cargo::rerun-if-env-changed={COMPILER_VARIABLE}");
    println!("cargo::rustc-link-arg=-Wl,-rpath,{}", libraries.display());
    ExitCode::SUCCESS
}
