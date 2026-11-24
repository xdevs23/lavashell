// SPDX-License-Identifier: GPL-3.0-only
use crate::animation::{Animatable, FiniteValue};
use crate::units::NumberError;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnimationError {
    #[error("an animation value must be finite")]
    Value(#[source] NumberError),
    #[error("the motion toward an animation value must be finite")]
    Motion(#[source] NumberError),
}

impl NamesNextStep for AnimationError {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
}

pub(crate) fn finite<T: Animatable>(value: T) -> Result<FiniteValue<T>, AnimationError> {
    FiniteValue::new(value).map_err(AnimationError::Value)
}
