// SPDX-License-Identifier: GPL-3.0-only
use crate::Painter;
use lavashell_core::frame::GpuFrameTime;
use lavashell_core::surface::{PerSurface, SurfaceId};
use lavashell_draw::{FrameId, PassTimings, TimingLabel, UntimedPasses};
use lavashell_effect_quality::DrawTimeKey;
use lavashell_ids::{IdCounter, IdsExhausted};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameTiming {
    Measured,
    #[default]
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TimedEffect {
    Chosen(DrawTimeKey),
    FirstDraw(DrawTimeKey),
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

#[derive(Clone, Default)]
struct SurfaceLabels {
    frame: Option<FrameLabel>,
    effects: Arc<BTreeMap<TimingLabel, TimedEffect>>,
}

struct FrameInFlight {
    surface: SurfaceId,
    labels: SurfaceLabels,
}

#[derive(Default)]
pub(crate) struct GpuTiming {
    frames: FrameTiming,
    backend: BackendPassTiming,
    label_ids: IdCounter,
    surfaces: BTreeMap<SurfaceId, SurfaceLabels>,
    in_flight: BTreeMap<FrameId, FrameInFlight>,
    frame_times: BTreeMap<SurfaceId, GpuFrameTime>,
}

impl TimedEffect {
    pub(crate) const fn key(self) -> DrawTimeKey {
        match self {
            Self::Chosen(key) | Self::FirstDraw(key) => key,
        }
    }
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
        self.surfaces.entry(surface).or_default().frame = frame;
        Ok(frame.map(|frame| frame.label))
    }

    pub(crate) fn label_effects(
        &mut self,
        surface: SurfaceId,
        timed: impl IntoIterator<Item = TimedEffect>,
    ) -> Result<BTreeMap<TimedEffect, TimingLabel>, IdsExhausted> {
        let earlier = self.surfaces.entry(surface).or_default();
        let mut kept: BTreeMap<TimedEffect, TimingLabel> = (earlier.effects.iter())
            .map(|(label, effect)| (*effect, *label))
            .collect();
        earlier.effects = Arc::default();
        if !self.passes_timed() {
            return Ok(BTreeMap::new());
        }
        let labelled: BTreeMap<TimedEffect, TimingLabel> = (timed.into_iter())
            .map(|effect| {
                (kept.remove(&effect))
                    .map_or_else(|| self.next_label(), Ok)
                    .map(|label| (effect, label))
            })
            .collect::<Result<_, _>>()?;
        self.surfaces.entry(surface).or_default().effects = Arc::new(
            (labelled.iter())
                .map(|(effect, label)| (*label, *effect))
                .collect(),
        );
        Ok(labelled)
    }

    fn record(
        &mut self,
        surface: SurfaceId,
        timings: &PassTimings,
    ) -> Vec<(TimedEffect, Duration)> {
        if let Some(labels) = self.surfaces.get_mut(&surface) {
            let labels = SurfaceLabels {
                frame: labels.frame.take(),
                effects: Arc::clone(&labels.effects),
            };
            if labels.frame.is_some() || !labels.effects.is_empty() {
                let in_flight = FrameInFlight { surface, labels };
                let _no_frame_had_the_id = self.in_flight.insert(timings.drawn, in_flight);
            }
        }
        let mut effects = Vec::new();
        for finished in &timings.finished {
            let Some(FrameInFlight { surface, labels }) = self.in_flight.remove(&finished.frame)
            else {
                continue;
            };
            let timed_effects: Vec<_> = (finished.passes.iter())
                .filter_map(|timing| Some((*labels.effects.get(&timing.label)?, timing.elapsed)))
                .collect();
            let frame_time = (labels.frame).and_then(|frame| {
                let timing = finished
                    .passes
                    .iter()
                    .find(|timing| timing.label == frame.label)?;
                Some(GpuFrameTime {
                    sequence: frame.sequence,
                    elapsed: timing
                        .elapsed
                        .saturating_sub(hidden_draw_time(&timed_effects)),
                })
            });
            if let Some(time) = frame_time {
                let _older_time = self.frame_times.insert(surface, time);
            }
            effects.extend(timed_effects);
        }
        effects
    }
}

fn hidden_draw_time(timed_effects: &[(TimedEffect, Duration)]) -> Duration {
    (timed_effects.iter())
        .filter(|(effect, _)| matches!(effect, TimedEffect::FirstDraw(_)))
        .map(|(_, elapsed)| *elapsed)
        .sum()
}

impl PerSurface for GpuTiming {
    fn forget_surface(&mut self, surface: SurfaceId) {
        let _forgotten_labels = self.surfaces.remove(&surface);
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
            Ok(timings) => {
                for (effect, elapsed) in self.gpu_timing.record(surface, timings) {
                    self.effect_planner.record_effect_time(effect, elapsed);
                }
            }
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
