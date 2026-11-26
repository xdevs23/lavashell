// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use clap::Parser;
use lavashell_example_support::{ExampleArguments, SizeArguments, Theme, report};
use lavashell_title_bar::{Error, INITIAL_SIZE};
use std::process::ExitCode;

#[derive(Parser)]
struct Arguments {
    #[command(flatten)]
    example: ExampleArguments,
    #[command(flatten)]
    size: SizeArguments,
}

fn main() -> ExitCode {
    lavashell_example_support::exit_code(run())
}

fn run() -> Result<(), Error> {
    let arguments = Arguments::parse();
    let theme = Theme::new(arguments.example.theme())?;
    let size = arguments.size.size().unwrap_or(INITIAL_SIZE);
    let app = lavashell_title_bar::app(arguments.example.app()?, &theme, size, |refusal| {
        report("window button", Error::SendWindowRequest(refusal));
    })?;
    Ok(lavashell_example_support::run(app)?)
}
