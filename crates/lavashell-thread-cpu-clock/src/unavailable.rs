// SPDX-License-Identifier: GPL-3.0-only
use std::time::Duration;

use crate::ThreadCpuClockError;

pub(crate) const fn on_thread() -> Result<Duration, ThreadCpuClockError> {
    Err(ThreadCpuClockError::Unavailable)
}
