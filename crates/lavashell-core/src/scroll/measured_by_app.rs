// SPDX-License-Identifier: GPL-3.0-only
use super::{Measurer, ScrollError, ScrollState};
use crate::{
    geometry::{Axis, Size},
    reactive::State,
    units::NonNegativeDp,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollLengths {
    pub viewport: NonNegativeDp,
    pub content: NonNegativeDp,
    pub line: NonNegativeDp,
}

#[derive(Clone)]
pub struct ScrollLengthsHandle(ScrollState);

impl ScrollState {
    #[must_use]
    pub fn measured_by_app(axis: Axis) -> (Self, ScrollLengthsHandle) {
        let state = Self::measured_by(axis, Measurer::App);
        (state.clone(), ScrollLengthsHandle(state))
    }
}

impl ScrollLengthsHandle {
    pub fn set(&self, lengths: ScrollLengths) -> Result<(), ScrollError> {
        let scroll = &self.0;
        let along_axis = |length: NonNegativeDp| scroll.axis.with_length(Size::ZERO, length.get());
        scroll.measure(
            along_axis(lengths.viewport),
            along_axis(lengths.content),
            lengths.line.get(),
            State::peek,
        )
    }
}

#[cfg(test)]
mod tests;
