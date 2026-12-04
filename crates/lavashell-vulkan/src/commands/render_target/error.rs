// SPDX-License-Identifier: GPL-3.0-only
use crate::ImageState;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};

#[derive(Debug, thiserror::Error)]
pub enum RenderTargetError {
    #[error("a recording tracks one render target, and this one already tracks a render target")]
    SecondTarget,
    #[error(
        "the recording draws into a render target, so only a submission with that target may run it"
    )]
    NotSubmitted,
    #[error("the recording did not track the render target it is submitted with")]
    NotTracked,
    #[error("the render target of a swapchain image is presented before a frame was drawn into it")]
    NotDrawn,
    #[error("the render target already holds the one frame it takes")]
    Drawn,
    #[error("the recording discards the image of a render target or host image that still exists")]
    ImageDiscarded,
    #[error("the recording leaves the image in {state:?} instead of the resting state {resting:?}")]
    NotResting {
        state: ImageState,
        resting: ImageState,
    },
}

impl NamesNextStep for RenderTargetError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::SecondTarget
            | Self::NotSubmitted
            | Self::NotTracked
            | Self::NotDrawn
            | Self::Drawn
            | Self::ImageDiscarded
            | Self::NotResting { .. } => NextStep::ReportTheFailure,
        }
    }
}
