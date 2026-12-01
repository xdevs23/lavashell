// SPDX-License-Identifier: GPL-3.0-only
use super::AospError;
use super::monotonic_clock::MonotonicClock;
#[cfg(target_os = "android")]
use super::{DisplayFrameDelivery, HostMessage};
#[cfg(target_os = "android")]
use crate::display_frames::DisplayFrames;
use crate::native_window::Presentation;
use lavashell_actor::{Clock, SteppedClock};
use std::sync::Arc;
#[cfg(target_os = "android")]
use std::sync::mpsc;

pub(super) enum FrameTimes {
    Display,
    Timeline(SteppedClock),
}

impl FrameTimes {
    pub(super) fn start_clock(&self) -> Result<Arc<dyn Clock>, AospError> {
        Ok(match self {
            Self::Display => {
                Arc::new(MonotonicClock::start().map_err(AospError::ReadMonotonicClock)?)
            }
            Self::Timeline(clock) => Arc::new(clock.clone()),
        })
    }

    pub(super) fn presentation(&self) -> Presentation {
        match self {
            Self::Display => Presentation::AtOnce,
            Self::Timeline(_) => Presentation::AtFrameTime,
        }
    }

    #[cfg(target_os = "android")]
    pub(super) fn start(
        &self,
        delivery: DisplayFrameDelivery,
        failures: mpsc::Sender<HostMessage>,
    ) -> Result<Option<DisplayFrames>, AospError> {
        let Self::Display = self else {
            return Ok(None);
        };
        let started = DisplayFrames::start(
            move |requested| delivery.deliver(requested),
            move |error| {
                let _ended_run_reads_nothing = failures.send(HostMessage::Failed(error.into()));
            },
        );
        Ok(Some(started?))
    }
}
