// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod error;
mod guest;
mod host;

use clap::Parser;
use error::Error;
use lavashell_example_support::{ExampleArguments, exit_code};
use lavashell_hosting::{FixedRate, NonZeroDuration, RefreshConfig};
use std::process::ExitCode;
use std::time::Duration;

include!(concat!(env!("OUT_DIR"), "/copy.rs"));

#[derive(Clone, Copy)]
struct RefreshArgument(RefreshConfig);

#[derive(Debug, thiserror::Error)]
enum RefreshParseError {
    #[error("expected variable, display, or positive milliseconds")]
    InvalidNumber(#[from] std::num::ParseIntError),
    #[error("refresh interval must be positive milliseconds")]
    ZeroInterval,
}

fn parse_refresh(text: &str) -> Result<RefreshArgument, RefreshParseError> {
    match text {
        "variable" => Ok(RefreshArgument(RefreshConfig::Variable)),
        "display" => Ok(RefreshArgument(RefreshConfig::Fixed(FixedRate::Display))),
        milliseconds => {
            let ms: u64 = milliseconds.parse()?;
            let interval = NonZeroDuration::new(Duration::from_millis(ms))
                .ok_or(RefreshParseError::ZeroInterval)?;
            Ok(RefreshArgument(RefreshConfig::Fixed(FixedRate::Interval(
                interval,
            ))))
        }
    }
}

#[derive(Parser)]
struct Arguments {
    #[command(flatten)]
    example: ExampleArguments,
    #[arg(long)]
    guest: bool,
    #[arg(long, value_parser = parse_refresh)]
    refresh: Option<RefreshArgument>,
}

fn main() -> ExitCode {
    exit_code(run())
}

fn run() -> Result<(), Error> {
    let arguments = Arguments::parse();
    let refresh = arguments.refresh.map(|argument| argument.0);
    if arguments.guest {
        guest::serve(refresh)
    } else {
        host::run(&arguments.example, refresh)
    }
}
