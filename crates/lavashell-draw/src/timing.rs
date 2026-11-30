// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::erased_failure::ErasedFailure;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimingLabel(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassTiming {
    pub label: TimingLabel,
    pub elapsed: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrameId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameTimings {
    pub frame: FrameId,
    pub passes: Vec<PassTiming>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassTimings {
    pub drawn: FrameId,
    pub finished: Vec<FrameTimings>,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum UntimedPasses {
    #[error("the {backend} backend draws on the CPU, where its passes take no GPU time")]
    DrawnOnTheCpu { backend: &'static str },
    #[error("the device of the {backend} backend cannot time the passes it draws")]
    DeviceWithoutTimestamps {
        backend: &'static str,
        #[source]
        cause: Arc<ErasedFailure>,
    },
}

impl FrameId {
    #[must_use]
    pub const fn numbered(number: u64) -> Self {
        Self(number)
    }
}

impl TimingLabel {
    #[must_use]
    pub const fn numbered(number: u64) -> Self {
        Self(number)
    }
}
