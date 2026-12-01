// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::SurfaceId;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::InputPress;

#[derive(Debug, thiserror::Error)]
pub enum WindowControlError {
    #[error(
        "the runtime requested a window control for the press {0:?}, whose device does not belong to a seat"
    )]
    NoSeat(InputPress),
    #[error("the runtime requested a window control for the surface {0:?}, which is not a window")]
    NotAWindow(SurfaceId),
}

impl NamesNextStep for WindowControlError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NoSeat(_) | Self::NotAWindow(_) => NextStep::ReportTheFailure,
        }
    }
}
