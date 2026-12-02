// SPDX-License-Identifier: GPL-3.0-only
use lavashell::prelude::{FontRegistrationError, NumberError};
use std::{num::ParseFloatError, time::TryFromFloatSecsError};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "the example fonts need {} set to the directory of their dependencies",
        crate::FONT_DIRECTORY
    )]
    FontDirectory,
    #[error("cannot load the example fonts")]
    Fonts(#[source] FontRegistrationError),
    #[error("the app is not set up to run")]
    Setup(#[from] lavashell::SetupError),
    #[error("the app failed")]
    App(#[source] lavashell::RunError),
    #[error("cannot create the frame log")]
    CreateFrameLog(#[source] csv::Error),
    #[error("cannot write a frame report to the frame log")]
    WriteFrameReport(#[source] csv::Error),
    #[error("cannot flush the frame log")]
    FlushFrameLog(#[source] std::io::Error),
    #[error("the value is not a number")]
    Number(#[source] ParseFloatError),
    #[error("a text scale must be finite and above zero")]
    TextScale,
    #[error("the value is not a duration in seconds")]
    Seconds(#[source] TryFromFloatSecsError),
    #[error("a length must be finite and at least zero")]
    Length(#[source] NumberError),
    #[error("cannot decode an icon of the example")]
    Icon(#[source] lavashell_lucide::Error),
}
