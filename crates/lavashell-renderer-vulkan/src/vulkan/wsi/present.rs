// SPDX-License-Identifier: GPL-3.0-only
use super::DrawnFrame;
use crate::Error;
use lavashell_core::FlagSet;
use lavashell_core::frame::{FrameTime, PresentationFlag, PresentationFlags};
use lavashell_platform::PresentationFeedback;
use lavashell_vulkan::PastPresentationTiming;
use std::collections::VecDeque;
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PresentationPolicy {
    Automatic,
    Explicit,
}

impl PresentationPolicy {
    fn check(self, time: Option<PresentationTime>) -> Result<(), Error> {
        if self == Self::Explicit && time.is_none() {
            return Err(Error::ExplicitTimestampRequired);
        }
        Ok(())
    }

    pub(super) fn after_submission(self, time: Option<PresentationTime>) -> Self {
        match time {
            Some(_) => Self::Explicit,
            None => self,
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::vulkan) struct PresentationTime(Duration);

impl PresentationTime {
    const LATEST: Duration = Duration::from_nanos(i64::MAX.unsigned_abs());

    pub(in crate::vulkan) fn new(time: Duration) -> Result<Self, Error> {
        if time.is_zero() || time > Self::LATEST {
            return Err(Error::PresentationTimeRange(time));
        }
        Ok(Self(time))
    }

    pub(super) fn time(self) -> Duration {
        self.0
    }
}

pub(super) fn before_acquisition<T>(
    policy: PresentationPolicy,
    time: Option<PresentationTime>,
    acquire: impl FnOnce() -> Result<DrawnFrame<T>, Error>,
) -> Result<DrawnFrame<T>, Error> {
    policy.check(time)?;
    acquire()
}

struct TrackedPresentation {
    present_id: NonZeroU32,
    frame: FrameTime,
}

pub(super) struct PendingPresentations {
    next_id: NonZeroU32,
    max_pending: NonZeroUsize,
    pending: VecDeque<TrackedPresentation>,
}

impl PendingPresentations {
    pub(super) fn new(max_pending: NonZeroUsize) -> Self {
        Self {
            next_id: NonZeroU32::MIN,
            max_pending,
            pending: VecDeque::new(),
        }
    }

    pub(super) fn reserve(&mut self) -> NonZeroU32 {
        let id = self.next_id;
        self.next_id = id.checked_add(1).unwrap_or(NonZeroU32::MIN);
        id
    }

    pub(super) fn record(&mut self, present_id: NonZeroU32, frame: FrameTime) {
        if self.pending.len() >= self.max_pending.get()
            && let Some(evicted) = self.pending.pop_front()
        {
            log::debug!(
                "dropping unconfirmed presentation timing for frame {}",
                evicted.frame.sequence
            );
        }
        self.pending
            .push_back(TrackedPresentation { present_id, frame });
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub(super) fn match_timings(
        &mut self,
        timings: &[PastPresentationTiming],
        refresh: Option<Duration>,
    ) -> Vec<PresentationFeedback> {
        let flags = PresentationFlags::new([
            PresentationFlag::Vsync,
            PresentationFlag::HardwareClock,
            PresentationFlag::HardwareCompletion,
        ]);
        let mut matched = Vec::new();
        for timing in timings {
            let Some(position) = self
                .pending
                .iter()
                .position(|entry| entry.present_id.get() == timing.present_id)
            else {
                continue;
            };
            drop(self.pending.drain(..position));
            let Some(entry) = self.pending.pop_front() else {
                continue;
            };
            if timing.actual_present_time.is_zero() {
                continue;
            }
            matched.push(PresentationFeedback {
                frame: entry.frame,
                time: timing.actual_present_time,
                refresh,
                flags,
            });
        }
        matched
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;

    fn frame(sequence: u64) -> FrameTime {
        FrameTime {
            now: Duration::from_millis(sequence * 10),
            presentation: Duration::from_millis(sequence * 10 + 11),
            delta: Duration::from_millis(10),
            refresh: Some(Duration::from_millis(11)),
            sequence,
        }
    }

    fn past(present_id: u32, actual_ms: u64) -> PastPresentationTiming {
        PastPresentationTiming {
            present_id,
            actual_present_time: Duration::from_millis(actual_ms),
        }
    }

    fn pending_with_limit(limit: usize) -> PendingPresentations {
        PendingPresentations::new(NonZeroUsize::new(limit).unwrap_or(NonZeroUsize::MIN))
    }

    #[test]
    fn explicit_times_reject_auto_and_signed_overflow() {
        let beyond = Duration::from_nanos(i64::MAX.unsigned_abs() + 1);
        for time in [Duration::ZERO, beyond, Duration::MAX] {
            assert!(matches!(
                PresentationTime::new(time),
                Err(Error::PresentationTimeRange(rejected)) if rejected == time
            ));
        }
    }

    #[test]
    fn explicit_times_keep_every_signed_nanosecond_value() -> Result<(), TestError> {
        for nanos in [1, 23_456_789, i64::MAX.unsigned_abs()] {
            let time = Duration::from_nanos(nanos);
            assert_eq!(PresentationTime::new(time)?.time(), time);
        }
        Ok(())
    }

    #[test]
    fn pending_checks_do_not_latch_a_time_and_explicit_submissions_require_future_times()
    -> Result<(), TestError> {
        let policy = PresentationPolicy::Automatic;
        let time = Some(PresentationTime::new(Duration::from_nanos(5_000))?);
        policy.check(time)?;
        policy.check(None)?;
        assert_eq!(policy.after_submission(None), PresentationPolicy::Automatic);
        let policy = policy.after_submission(time);
        assert!(matches!(
            policy.check(None),
            Err(Error::ExplicitTimestampRequired)
        ));
        let later = PresentationTime::new(Duration::from_micros(19))?;
        policy.check(Some(later))?;
        Ok(())
    }

    #[test]
    fn reserved_present_ids_wrap_past_zero() {
        let mut pending = PendingPresentations {
            next_id: NonZeroU32::MAX,
            ..pending_with_limit(4)
        };
        assert_eq!(pending.reserve(), NonZeroU32::MAX);
        assert_eq!(pending.reserve(), NonZeroU32::MIN);
        assert_eq!(pending.reserve().get(), 2);
    }

    #[test]
    fn matched_timings_return_tracked_frames_and_drop_superseded_ones() {
        let mut pending = pending_with_limit(8);
        let first = pending.reserve();
        pending.record(first, frame(1));
        let second = pending.reserve();
        pending.record(second, frame(2));
        let third = pending.reserve();
        pending.record(third, frame(3));
        let refresh = Some(Duration::from_nanos(11_111_111));
        let feedback = pending.match_timings(&[past(99, 50), past(second.get(), 42)], refresh);
        assert_eq!(feedback.len(), 1);
        assert_eq!(feedback[0].frame.sequence, 2);
        assert_eq!(feedback[0].time, Duration::from_millis(42));
        assert_eq!(feedback[0].refresh, refresh);
        assert!(feedback[0].flags.contains(PresentationFlag::Vsync));
        assert!(feedback[0].flags.contains(PresentationFlag::HardwareClock));
        assert!(
            feedback[0]
                .flags
                .contains(PresentationFlag::HardwareCompletion)
        );
        assert!(!pending.is_empty());
        let zero_time = pending.match_timings(&[past(third.get(), 0)], refresh);
        assert!(zero_time.is_empty());
        assert!(pending.is_empty());
    }

    #[test]
    fn pending_presentations_drop_oldest_entries_beyond_their_bound() {
        let mut pending = pending_with_limit(2);
        let first = pending.reserve();
        pending.record(first, frame(1));
        let second = pending.reserve();
        pending.record(second, frame(2));
        let third = pending.reserve();
        pending.record(third, frame(3));
        let dropped = pending.match_timings(&[past(first.get(), 10)], None);
        assert!(dropped.is_empty());
        let kept = pending.match_timings(&[past(second.get(), 20), past(third.get(), 30)], None);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].frame.sequence, 2);
        assert_eq!(kept[1].frame.sequence, 3);
        assert!(pending.is_empty());
    }
}
