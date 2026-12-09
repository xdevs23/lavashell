// SPDX-License-Identifier: GPL-3.0-only
use lavashell_hosting_protocol as protocol;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NonZeroDuration(protocol::NonZeroDuration);

impl NonZeroDuration {
    #[must_use]
    pub const fn new(duration: Duration) -> Option<Self> {
        match protocol::NonZeroDuration::new(duration) {
            Some(duration) => Some(Self(duration)),
            None => None,
        }
    }

    #[must_use]
    pub const fn get(self) -> Duration {
        self.0.get()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FixedRate {
    Display,
    Interval(NonZeroDuration),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RefreshConfig {
    #[default]
    Variable,
    Fixed(FixedRate),
}

impl From<RefreshConfig> for protocol::RefreshConfig {
    fn from(config: RefreshConfig) -> Self {
        match config {
            RefreshConfig::Variable => Self::Variable,
            RefreshConfig::Fixed(FixedRate::Display) => Self::Fixed(protocol::FixedRate::Display),
            RefreshConfig::Fixed(FixedRate::Interval(interval)) => {
                Self::Fixed(protocol::FixedRate::Interval(interval.0))
            }
        }
    }
}
