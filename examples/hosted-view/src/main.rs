// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod error;
mod guest;
mod host;

use clap::Parser;
use error::Error;
use lavashell_example_support::{ExampleArguments, exit_code};
use std::process::ExitCode;

include!(concat!(env!("OUT_DIR"), "/copy.rs"));

#[derive(Parser)]
struct Arguments {
    #[command(flatten)]
    example: ExampleArguments,
    #[arg(long)]
    guest: bool,
}

fn main() -> ExitCode {
    exit_code(run())
}

fn run() -> Result<(), Error> {
    let arguments = Arguments::parse();
    if arguments.guest {
        guest::serve()
    } else {
        host::run(&arguments.example)
    }
}
