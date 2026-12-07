// SPDX-License-Identifier: GPL-3.0-only

use crate::SurfaceId;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FrameSequence(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "WireDuration", into = "WireDuration")]
pub struct MonotonicInstant(pub Duration);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "WireDuration", into = "WireDuration")]
pub struct NonZeroDuration(Duration);

impl NonZeroDuration {
    #[must_use]
    pub const fn new(duration: Duration) -> Option<Self> {
        if duration.is_zero() {
            None
        } else {
            Some(Self(duration))
        }
    }

    #[must_use]
    pub const fn get(self) -> Duration {
        self.0
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct WireDuration {
    seconds: u64,
    nanoseconds: u32,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DurationDecodeError {
    #[error("a duration arrived with {nanoseconds} nanoseconds, a whole second or more")]
    NanosecondsPastSecond { nanoseconds: u32 },
    #[error("a duration that must not be zero arrived as zero")]
    Zero,
}

impl WireDuration {
    const NANOSECONDS_PER_SECOND: u32 = 1_000_000_000;

    fn duration(self) -> Result<Duration, DurationDecodeError> {
        if self.nanoseconds < Self::NANOSECONDS_PER_SECOND {
            Ok(Duration::new(self.seconds, self.nanoseconds))
        } else {
            Err(DurationDecodeError::NanosecondsPastSecond {
                nanoseconds: self.nanoseconds,
            })
        }
    }
}

impl From<Duration> for WireDuration {
    fn from(duration: Duration) -> Self {
        Self {
            seconds: duration.as_secs(),
            nanoseconds: duration.subsec_nanos(),
        }
    }
}

impl From<MonotonicInstant> for WireDuration {
    fn from(instant: MonotonicInstant) -> Self {
        instant.0.into()
    }
}

impl TryFrom<WireDuration> for MonotonicInstant {
    type Error = DurationDecodeError;

    fn try_from(wire: WireDuration) -> Result<Self, DurationDecodeError> {
        wire.duration().map(Self)
    }
}

impl From<NonZeroDuration> for WireDuration {
    fn from(duration: NonZeroDuration) -> Self {
        duration.0.into()
    }
}

impl TryFrom<WireDuration> for NonZeroDuration {
    type Error = DurationDecodeError;

    fn try_from(wire: WireDuration) -> Result<Self, DurationDecodeError> {
        Self::new(wire.duration()?).ok_or(DurationDecodeError::Zero)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefreshConfig {
    Variable,
    Fixed(FixedRate),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FixedRate {
    Display,
    Interval(NonZeroDuration),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RefreshTarget {
    Scene,
    Surface(SurfaceId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshSetting {
    pub target: RefreshTarget,
    pub refresh: RefreshConfig,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameDue {
    pub target: RefreshTarget,
    pub presentation: MonotonicInstant,
    pub refresh: Option<NonZeroDuration>,
    pub sequence: FrameSequence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presented {
    pub target: RefreshTarget,
    pub sequence: Option<FrameSequence>,
    pub at: MonotonicInstant,
    pub refresh: Option<NonZeroDuration>,
}
