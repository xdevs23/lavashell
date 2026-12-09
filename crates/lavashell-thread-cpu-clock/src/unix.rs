// SPDX-License-Identifier: GPL-3.0-only
use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};

use crate::ThreadCpuClockError;

pub(crate) fn on_thread() -> Result<Duration, ThreadCpuClockError> {
    Ok(Duration::try_from(clock_gettime(ClockId::ThreadCPUTime))?)
}
