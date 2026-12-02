// SPDX-License-Identifier: GPL-3.0-only
use super::ProgramId;
use crate::DrawError;
use crate::scalar::ScalarError;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};

#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct ProgramError(DrawError);

impl ProgramError {
    #[must_use]
    pub fn parameters(program: ProgramId, expected: usize, found: usize) -> Self {
        Self(DrawError::ProgramParameters {
            program,
            expected,
            found,
        })
    }
}

impl From<ScalarError> for ProgramError {
    fn from(error: ScalarError) -> Self {
        Self(error.into())
    }
}

#[must_use]
pub fn program_error_from_draw(error: DrawError) -> ProgramError {
    ProgramError(error)
}

#[must_use]
pub fn draw_error_from_program(ProgramError(error): ProgramError) -> DrawError {
    error
}

impl NamesNextStep for ProgramError {
    fn next_step(&self) -> NextStep {
        self.0.next_step()
    }
}
