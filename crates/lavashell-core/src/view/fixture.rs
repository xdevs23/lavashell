// SPDX-License-Identifier: GPL-3.0-only
use super::{InputEvent, InputTime, TouchSample};
use std::time::Duration;

#[must_use]
pub fn input_time_at_millis(millis: u64) -> InputTime {
    InputTime(Duration::from_millis(millis))
}

#[must_use]
pub fn taken_at_millis(sample: TouchSample, millis: u64) -> TouchSample {
    TouchSample {
        time: input_time_at_millis(millis),
        ..sample
    }
}

#[must_use]
pub fn touch_move(sample: TouchSample) -> InputEvent {
    InputEvent::TouchMove(sample)
}
