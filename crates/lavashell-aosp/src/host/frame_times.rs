// SPDX-License-Identifier: GPL-3.0-only
#[cfg(target_os = "android")]
use super::{AospError, HostMessage};
#[cfg(target_os = "android")]
use crate::display_frames::DisplayFrames;
use crate::native_window::Presentation;
use lavashell_actor::{Clock, SteppedClock, SystemClock};
#[cfg(target_os = "android")]
use std::ops::ControlFlow;
use std::sync::Arc;
#[cfg(target_os = "android")]
use std::sync::mpsc;

pub(super) enum FrameTimes {
    Display(SystemClock),
    Timeline(SteppedClock),
}

impl FrameTimes {
    pub(super) fn clock(&self) -> Arc<dyn Clock> {
        match self {
            Self::Display(clock) => Arc::new(*clock),
            Self::Timeline(clock) => Arc::new(clock.clone()),
        }
    }

    pub(super) fn presentation(&self) -> Presentation {
        match self {
            Self::Display(_) => Presentation::AtOnce,
            Self::Timeline(_) => Presentation::AtFrameTime,
        }
    }

    #[cfg(target_os = "android")]
    pub(super) fn start(
        &self,
        wake: &mpsc::Sender<HostMessage>,
    ) -> Result<Option<DisplayFrames>, AospError> {
        let Self::Display(_system_clock_moves_by_itself) = self else {
            return Ok(None);
        };
        let (frames, failures) = (wake.clone(), wake.clone());
        let started = DisplayFrames::start(
            move || {
                if frames.send(HostMessage::DisplayFrame).is_ok() {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            },
            move |error| {
                let _ended_run_reads_nothing = failures.send(HostMessage::Failed(error.into()));
            },
        );
        Ok(Some(started?))
    }
}
