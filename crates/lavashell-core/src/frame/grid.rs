// SPDX-License-Identifier: GPL-3.0-only
use crate::numbers::duration_from_nanos;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameGrid {
    first: Duration,
    interval: Duration,
}

impl FrameGrid {
    #[must_use]
    pub fn new(first: Duration, interval: Duration) -> Option<Self> {
        (!interval.is_zero()).then_some(Self { first, interval })
    }

    pub(crate) fn first(self) -> Duration {
        self.first
    }

    pub(crate) fn interval(self) -> Duration {
        self.interval
    }

    pub(crate) fn at_or_before(self, time: Duration) -> Option<Duration> {
        self.intervals_until(time)
            .map(|intervals| self.point(intervals))
    }

    pub(crate) fn before(self, time: Duration) -> Option<Duration> {
        let since_first = (time.checked_sub(self.first)).filter(|since| !since.is_zero())?;
        Some(self.point(since_first.as_nanos().div_ceil(self.interval.as_nanos()) - 1))
    }

    pub(crate) fn at_or_after(self, time: Duration) -> Duration {
        (self.at_or_before(time))
            .filter(|point| *point == time)
            .unwrap_or_else(|| self.after(time))
    }

    #[must_use]
    pub fn after(self, time: Duration) -> Duration {
        (self.intervals_until(time)).map_or(self.first, |intervals| self.point(intervals + 1))
    }

    fn intervals_until(self, time: Duration) -> Option<u128> {
        let since_first = time.checked_sub(self.first)?;
        Some(since_first.as_nanos() / self.interval.as_nanos())
    }

    fn point(self, intervals: u128) -> Duration {
        duration_from_nanos(self.first.as_nanos() + self.interval.as_nanos() * intervals)
    }
}
