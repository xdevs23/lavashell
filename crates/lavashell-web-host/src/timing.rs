// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::view::InputTime;
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DomTimestamp(pub f64);

impl DomTimestamp {
    #[must_use]
    pub fn duration(self) -> Option<Duration> {
        let millisecond = Duration::from_millis(1).as_secs_f64();
        Duration::try_from_secs_f64(self.0 * millisecond).ok()
    }

    pub(crate) fn input_time(self) -> Option<InputTime> {
        self.duration().map(InputTime)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameSequence {
    FollowsPrevious,
    StartsAfterPause,
}

const MEASURED_INTERVALS: usize = 7;
const FEWEST_INTERVALS_OUTVOTING_ONE_OUTLIER: usize = 3;

#[derive(Debug, Default)]
pub(crate) struct FrameCadence {
    last: Option<Duration>,
    intervals: VecDeque<Duration>,
}

impl FrameCadence {
    pub(crate) fn record(&mut self, at: Duration, sequence: FrameSequence) {
        let clamped = self.last.map_or(at, |last| at.max(last));
        let interval = self
            .last
            .filter(|_| sequence == FrameSequence::FollowsPrevious)
            .and_then(|last| clamped.checked_sub(last))
            .filter(|interval| !interval.is_zero());
        self.last = Some(clamped);
        if let Some(interval) = interval {
            self.measure(interval);
        }
    }

    fn measure(&mut self, interval: Duration) {
        if self.intervals.len() < MEASURED_INTERVALS {
            self.intervals.push_back(interval);
        } else if let Some(oldest) = self.intervals.front_mut() {
            *oldest = interval;
            self.intervals.rotate_left(1);
        }
    }

    pub(crate) fn refresh(&self) -> Option<Duration> {
        if self.intervals.len() < FEWEST_INTERVALS_OUTVOTING_ONE_OUTLIER {
            return None;
        }
        let mut sorted: Vec<Duration> = self.intervals.iter().copied().collect();
        sorted.sort_unstable();
        sorted.get(sorted.len() / 2).copied()
    }

    pub(crate) fn forget_refresh(&mut self) {
        self.intervals.clear();
    }
}

#[cfg(test)]
mod tests;
