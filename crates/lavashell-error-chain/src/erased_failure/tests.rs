// SPDX-License-Identifier: GPL-3.0-only
use super::ErasedFailure;
use crate::message_chain;
use crate::next_step::{NamesNextStep, NextStep};
use std::error::Error;
use std::fmt;

#[derive(Debug)]
struct DeviceLost;

impl fmt::Display for DeviceLost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the GPU device was lost")
    }
}

impl Error for DeviceLost {}

#[derive(Debug)]
struct DrawFailed(DeviceLost);

impl fmt::Display for DrawFailed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a frame could not be drawn")
    }
}

impl Error for DrawFailed {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.0)
    }
}

impl NamesNextStep for DrawFailed {
    fn next_step(&self) -> NextStep {
        NextStep::UpdateGraphicsDriver
    }
}

#[test]
fn an_erased_failure_reads_as_its_cause_with_each_message_once() {
    assert_eq!(
        message_chain(ErasedFailure::of(DrawFailed(DeviceLost))),
        "a frame could not be drawn: the GPU device was lost"
    );
}

#[test]
fn an_erased_failure_names_the_next_step_of_its_cause() {
    assert_eq!(
        ErasedFailure::of(DrawFailed(DeviceLost)).next_step(),
        NextStep::UpdateGraphicsDriver
    );
}
