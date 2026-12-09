// SPDX-License-Identifier: GPL-3.0-only
use crate::display::UnusableLayout;
use crate::host::WebHostError;
use lavashell_core::input_method::{OffBoundary, PreeditError};
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::FrameFailure;

pub(crate) type TestResult<T = ()> = Result<T, TestError>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestError {
    #[error("the host refused an event")]
    Host(#[from] WebHostError),
    #[error("a canvas layout was refused")]
    Layout(#[from] UnusableLayout),
    #[error("an id could not be issued")]
    Ids(#[from] IdsExhausted),
    #[error("a preedit could not be made")]
    Preedit(#[from] PreeditError),
    #[error("a surrounding text could not be made")]
    SurroundingText(#[from] OffBoundary),
    #[error("a reported local could not be read")]
    Frame(#[from] FrameFailure),
}
