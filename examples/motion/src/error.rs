// SPDX-License-Identifier: GPL-3.0-only
use lavashell::errors::NextStep;
use lavashell::prelude::{AnimationError, ContourError, KeyframesError, NumberError};
use lavashell_example_support::{ExampleError, ExampleStep};
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Example(#[from] lavashell_example_support::Error),
    #[error(transparent)]
    Setup(#[from] lavashell::SetupError),
    #[error("cannot sample a contour of the morph")]
    Contour(#[source] ContourError),
    #[error("cannot count the samples of the morph")]
    MorphSamples,
    #[error("the count of samples of the morph does not fit in the memory of this device")]
    MorphSampleCount(#[source] TryFromIntError),
    #[error("the keys of the timeline are invalid")]
    Timeline(#[source] KeyframesError),
    #[error("a motion of the demo cannot take its value")]
    Motion(#[source] AnimationError),
    #[error("the back gesture could not turn the drag into a finite share across the stage")]
    Drag(#[source] NumberError),
}

impl ExampleError for Error {
    type Step = ExampleStep;

    fn next_step(&self) -> ExampleStep {
        match self {
            Self::Example(error) => error.next_step(),
            Self::Setup(_)
            | Self::Contour(_)
            | Self::MorphSamples
            | Self::MorphSampleCount(_)
            | Self::Timeline(_)
            | Self::Motion(_)
            | Self::Drag(_) => NextStep::ReportTheFailure.into(),
        }
    }
}
