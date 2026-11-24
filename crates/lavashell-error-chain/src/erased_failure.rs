// SPDX-License-Identifier: GPL-3.0-only
use crate::next_step::{NamesNextStep, NextStep};
use std::error::Error;
use std::fmt;

pub trait ErasedCause: Error + NamesNextStep + Send + Sync + 'static {}

impl<E: Error + NamesNextStep + Send + Sync + 'static> ErasedCause for E {}

#[derive(Debug)]
pub struct ErasedFailure {
    cause: Box<dyn ErasedCause>,
}

impl ErasedFailure {
    pub fn of(cause: impl ErasedCause) -> Self {
        Self {
            cause: Box::new(cause),
        }
    }
}

impl fmt::Display for ErasedFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.cause, formatter)
    }
}

impl Error for ErasedFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause.source()
    }
}

impl NamesNextStep for ErasedFailure {
    fn next_step(&self) -> NextStep {
        self.cause.next_step()
    }
}

#[cfg(test)]
mod tests;
