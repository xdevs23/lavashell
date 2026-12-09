// SPDX-License-Identifier: GPL-3.0-only
use super::output::{BrowserCommand, HostOutput, view};
use crate::timing::{DomTimestamp, FrameCadence, FrameSequence};
use lavashell_core::frame::FrameDemand;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{OutputEvent, OutputId, TimingEvent};
use std::time::Duration;

#[derive(Debug)]
pub(super) struct AnimationFrames {
    output: OutputId,
    demand: FrameDemand,
    requested: Option<FrameSequence>,
    cadence: FrameCadence,
    reported_refresh: Option<Duration>,
}

impl AnimationFrames {
    pub(super) fn new(output: OutputId) -> Self {
        Self {
            output,
            demand: FrameDemand::Idle,
            requested: None,
            cadence: FrameCadence::default(),
            reported_refresh: None,
        }
    }

    pub(super) fn change_demand(&mut self, demand: FrameDemand) -> Option<HostOutput> {
        self.demand = demand;
        (demand == FrameDemand::Wanted && self.requested.is_none()).then(|| {
            self.requested = Some(FrameSequence::StartsAfterPause);
            HostOutput::from(BrowserCommand::RequestAnimationFrame)
        })
    }

    pub(super) fn show_frame(
        &mut self,
        timestamp: DomTimestamp,
        shown: Option<SurfaceId>,
    ) -> Vec<HostOutput> {
        let sequence = self
            .requested
            .take()
            .unwrap_or(FrameSequence::StartsAfterPause);
        if let Some(at) = timestamp.duration() {
            self.cadence.record(at, sequence);
        }
        let mut outputs: Vec<HostOutput> = self.report_refresh().into_iter().collect();
        if let Some(surface) = shown.filter(|_| self.demand == FrameDemand::Wanted) {
            self.requested = Some(FrameSequence::FollowsPrevious);
            outputs.extend([
                HostOutput::Timing(TimingEvent::DisplayReady(surface)),
                HostOutput::from(BrowserCommand::RequestAnimationFrame),
            ]);
        }
        outputs
    }

    pub(super) fn forget_refresh(&mut self) -> Option<HostOutput> {
        self.cadence.forget_refresh();
        self.report_refresh()
    }

    fn report_refresh(&mut self) -> Option<HostOutput> {
        let refresh = self.cadence.refresh();
        (refresh != self.reported_refresh).then(|| {
            self.reported_refresh = refresh;
            view(OutputEvent::Refresh(self.output, refresh))
        })
    }
}
