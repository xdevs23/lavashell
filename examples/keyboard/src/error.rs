// SPDX-License-Identifier: GPL-3.0-only
use lavashell::errors::NextStep;
use lavashell::prelude::AnimationError;
use lavashell_example_support::{ExampleError, ExampleStep};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Example(#[from] lavashell_example_support::Error),
    #[error(transparent)]
    Setup(#[from] lavashell::SetupError),
    #[error("the keyboard of the scene cannot be made")]
    Keyboard(#[source] AnimationError),
}

impl ExampleError for Error {
    type Step = ExampleStep;

    fn next_step(&self) -> ExampleStep {
        match self {
            Self::Example(error) => error.next_step(),
            Self::Setup(_) | Self::Keyboard(_) => NextStep::ReportTheFailure.into(),
        }
    }
}
