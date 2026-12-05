// SPDX-License-Identifier: GPL-3.0-only
use super::{InputEvent, InputTime, TouchSample, View};
use crate::geometry::Point;
use crate::ui::TouchId;
use std::time::Duration;

#[must_use]
pub fn input_time_at_millis(millis: u64) -> InputTime {
    InputTime(Duration::from_millis(millis))
}

pub fn press_and_release_at(view: &mut View, at: Point) {
    view.input(InputEvent::Press(at));
    view.input(InputEvent::Release(at));
}

#[must_use]
pub fn finger_at_millis(id: TouchId, at: Point, millis: u64) -> TouchSample {
    TouchSample::finger(id, at, input_time_at_millis(millis))
}
