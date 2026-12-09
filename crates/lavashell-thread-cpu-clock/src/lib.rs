// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(not(unix), path = "unavailable.rs")]
mod clock;
#[cfg(test)]
mod tests;

use std::marker::PhantomData;
use std::num::TryFromIntError;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ThreadCpuClockError {
    #[error("the CPU clock of the thread reported a time outside the range of a duration")]
    OutOfRange(#[from] TryFromIntError),
    #[error("the target has no CPU clock per thread")]
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadCpuStamp {
    on_thread: Duration,
    stays_on_its_thread: PhantomData<*const ()>,
}

impl ThreadCpuStamp {
    pub fn now() -> Result<Self, ThreadCpuClockError> {
        clock::on_thread().map(|on_thread| Self {
            on_thread,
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
