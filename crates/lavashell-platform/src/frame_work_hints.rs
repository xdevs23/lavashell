// SPDX-License-Identifier: GPL-3.0-only
use std::fmt;
use std::io;
use std::num::NonZeroI32;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrameWorkThread(NonZeroI32);

impl FrameWorkThread {
    #[must_use]
    pub const fn from_raw(id: i32) -> Option<Self> {
        if id > 0 {
            match NonZeroI32::new(id) {
                Some(id) => Some(Self(id)),
                None => None,
            }
        } else {
            None
        }
    }

    #[must_use]
    pub const fn raw(self) -> i32 {
        self.0.get()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameWorkHintUnavailable {
    UnsupportedApi,
    ServiceUnavailable,
    SessionRejected,
}

impl fmt::Display for FrameWorkHintUnavailable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnsupportedApi => "the platform does not expose frame work hints",
            Self::ServiceUnavailable => "the platform frame work hint service is unavailable",
            Self::SessionRejected => "the platform declined to open a frame work hint session",
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FrameWorkHintError {
    #[error("a frame work hint session requires at least one thread")]
    EmptyThreads,
    #[error("a frame work hint duration must be positive and fit in signed nanoseconds")]
    InvalidDuration,
    #[error("the platform rejected a frame work hint update")]
    System(#[source] io::Error),
}

pub enum FrameWorkHintSessionOpen {
    Opened(Box<dyn FrameWorkHintSession>),
    Unavailable(FrameWorkHintUnavailable),
}

pub trait FrameWorkHintSession: Send + 'static {
    fn update_target_work_duration(
        &mut self,
        target_work_duration: Duration,
    ) -> Result<(), FrameWorkHintError>;

    fn report_actual_work_duration(
        &mut self,
        actual_work_duration: Duration,
    ) -> Result<(), FrameWorkHintError>;
}

pub trait FrameWorkHints: Send + Sync + 'static {
    fn current_thread(&self) -> Option<FrameWorkThread>;

    fn open_session(
        &self,
        threads: &[FrameWorkThread],
        target_work_duration: Duration,
    ) -> Result<FrameWorkHintSessionOpen, FrameWorkHintError>;
}
