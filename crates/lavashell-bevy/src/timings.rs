// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell_draw::{FrameMetrics, ThreadCpuClockError};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct OverlayTiming {
    pub submit: Result<Duration, ThreadCpuClockError>,
    pub host_flush: Result<Duration, ThreadCpuClockError>,
    pub drawn: FrameMetrics,
}

#[derive(Debug)]
pub struct OverlayOutcome {
    pub sequence: u64,
    pub result: Result<OverlayTiming, Error>,
}
