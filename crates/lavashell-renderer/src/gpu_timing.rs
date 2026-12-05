// SPDX-License-Identifier: GPL-3.0-only
use crate::Painter;
use lavashell_core::frame::GpuFrameTime;
use lavashell_core::surface::{PerSurface, SurfaceId};
use lavashell_draw::{FrameId, PassTimings, TimingLabel, UntimedPasses};
use lavashell_ids::{IdCounter, IdsExhausted};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameTiming {
    Measured,
    #[default]
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BackendPassTiming {
    #[default]
    Unknown,
    Timed,
    Untimed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameLabel {
    label: TimingLabel,
    sequence: u64,
}

struct FrameInFlight {
    surface: SurfaceId,
    frame: FrameLabel,
}

#[derive(Default)]
pub(crate) struct GpuTiming {
    frames: FrameTiming,
    backend: BackendPassTiming,
    label_ids: IdCounter,
    unrecorded_frames: BTreeMap<SurfaceId, FrameLabel>,
    in_flight: BTreeMap<FrameId, FrameInFlight>,
    frame_times: BTreeMap<SurfaceId, GpuFrameTime>,
}

impl GpuTiming {
    fn next_label(&mut self) -> Result<TimingLabel, IdsExhausted> {
        self.label_ids.next_id().map(TimingLabel::numbered)
    }

    fn passes_timed(&self) -> bool {
        self.backend == BackendPassTiming::Timed
    }

    pub(crate) fn frame_label(
        &mut self,
        surface: SurfaceId,
        sequence: u64,
    ) -> Result<Option<TimingLabel>, IdsExhausted> {
        let frame = (self.frames == FrameTiming::Measured && self.passes_timed())
            .then(|| {
                self.next_label()
                    .map(|label| FrameLabel { label, sequence })
            })
            .transpose()?;
        match frame {
            Some(frame) => {
                let _older_label = self.unrecorded_frames.insert(surface, frame);
            }
            None => {
                let _older_label = self.unrecorded_frames.remove(&surface);
            }
        }
        Ok(frame.map(|frame| frame.label))
    }

    fn record(&mut self, surface: SurfaceId, timings: &PassTimings) {
        if let Some(frame) = self.unrecorded_frames.remove(&surface) {
            let in_flight = FrameInFlight { surface, frame };
            let _no_frame_had_the_id = self.in_flight.insert(timings.drawn, in_flight);
        }
        for finished in &timings.finished {
            let Some(FrameInFlight { surface, frame }) = self.in_flight.remove(&finished.frame)
            else {
                continue;
            };
            let timing = (finished.passes.iter()).find(|timing| timing.label == frame.label);
            if let Some(timing) = timing {
                let time = GpuFrameTime {
                    sequence: frame.sequence,
                    elapsed: timing.elapsed,
                };
                let _older_time = self.frame_times.insert(surface, time);
            }
        }
    }
}

impl PerSurface for GpuTiming {
    fn forget_surface(&mut self, surface: SurfaceId) {
        let _forgotten_label = self.unrecorded_frames.remove(&surface);
        (self.in_flight).retain(|_, in_flight| in_flight.surface != surface);
        let _forgotten_time = self.frame_times.remove(&surface);
    }
}

impl Painter {
    pub fn time_gpu_frames(&mut self, frames: FrameTiming) {
        self.gpu_timing.frames = frames;
    }

    pub fn time_passes_on(&mut self, backend: Result<(), UntimedPasses>) {
        self.gpu_timing.backend = match backend {
            Ok(()) => BackendPassTiming::Timed,
            Err(_the_backend_draws_without_pass_timers) => BackendPassTiming::Untimed,
        };
        self.gpu_timing.in_flight.clear();
    }

    pub fn record_gpu_timings(
        &mut self,
        surface: SurfaceId,
        timings: &Result<PassTimings, UntimedPasses>,
    ) {
        match timings {
            Ok(timings) => self.gpu_timing.record(surface, timings),
            Err(_the_backend_draws_without_pass_timers) => {
                self.gpu_timing.backend = BackendPassTiming::Untimed;
            }
        }
    }

    pub fn take_gpu_frame_time(&mut self, surface: SurfaceId) -> Option<GpuFrameTime> {
        self.gpu_timing.frame_times.remove(&surface)
    }
}

#[cfg(test)]
mod tests;
