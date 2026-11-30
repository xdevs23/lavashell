// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use std::marker::PhantomData;
use std::num::TryFromIntError;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the CPU clock of the thread reported a time outside the range of a duration")]
pub struct ThreadCpuClockError(#[from] TryFromIntError);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadCpuStamp {
    on_thread: Duration,
    stays_on_its_thread: PhantomData<*const ()>,
}

impl ThreadCpuStamp {
    pub fn now() -> Result<Self, ThreadCpuClockError> {
        let stamp = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Ok(Self {
            on_thread: Duration::try_from(stamp)?,
            stays_on_its_thread: PhantomData,
        })
    }

    #[must_use]
    pub const fn until(self, later: Self) -> Duration {
        later.on_thread.saturating_sub(self.on_thread)
    }

    pub fn elapsed(self) -> Result<Duration, ThreadCpuClockError> {
        Self::now().map(|now| self.until(now))
    }
}
