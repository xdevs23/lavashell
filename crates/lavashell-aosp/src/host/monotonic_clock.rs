// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Clock, SystemClock, Timeout, Waiter};
use rustix::time::{ClockId, Timespec, clock_gettime};
use std::num::TryFromIntError;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(crate) struct MonotonicClock {
    at_start: Duration,
    since_start: SystemClock,
}

impl MonotonicClock {
    pub(super) fn start() -> Result<Self, TryFromIntError> {
        Self::start_at(clock_gettime(ClockId::Monotonic))
    }

    pub(crate) fn start_at(reading: Timespec) -> Result<Self, TryFromIntError> {
        Ok(Self {
            at_start: Duration::try_from(reading)?,
            since_start: SystemClock::start(),
        })
    }
}

impl Clock for MonotonicClock {
    fn now(&self) -> Duration {
        self.at_start + self.since_start.now()
    }

    fn waiter(
        &self,
        _deadlines_pass_by_themselves: Arc<dyn Fn() + Send + Sync>,
    ) -> Box<dyn Waiter> {
        Box::new(*self)
    }
}

impl Waiter for MonotonicClock {
    fn wait_until(&self, deadline: Option<Duration>) -> Timeout {
        Timeout::until(deadline, self.now())
    }
}
