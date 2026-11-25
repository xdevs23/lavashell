// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::platform::GestureThresholds;
use lavashell_core::units::Dp;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub(crate) struct GestureReading {
    pub(crate) slop: Dp,
    pub(crate) long_press_milliseconds: i32,
    pub(crate) double_tap_milliseconds: i32,
}

impl GestureReading {
    pub(crate) fn thresholds(self) -> Option<GestureThresholds> {
        Some(GestureThresholds {
            slop: self.slop,
            long_press: duration_of_milliseconds(self.long_press_milliseconds)?,
            double_press: duration_of_milliseconds(self.double_tap_milliseconds)?,
        })
    }
}

fn duration_of_milliseconds(milliseconds: i32) -> Option<Duration> {
    u64::try_from(milliseconds).ok().map(Duration::from_millis)
}
