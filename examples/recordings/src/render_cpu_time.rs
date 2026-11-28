// SPDX-License-Identifier: GPL-3.0-only
use lavashell::core::surface::SurfaceId;
use lavashell::renderer::FrameTiming;
use lavashell_test_platform::{RecordedFrame, RenderCpuTime};
use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

pub struct RenderCpuTimes {
    frames: Vec<FrameRenderCpuTime>,
    gpu_timing: FrameTiming,
}

struct FrameRenderCpuTime {
    surface: SurfaceId,
    sequence: u64,
    spent: RenderCpuTime,
}

struct Summary {
    median: Duration,
    tenth_percentile: Duration,
    ninetieth_percentile: Duration,
}

pub struct LabelledRenderCpuTimes<'a> {
    recording: &'a str,
    times: &'a RenderCpuTimes,
}

impl RenderCpuTimes {
    pub(crate) fn of<'a>(
        frames: impl IntoIterator<Item = &'a RecordedFrame>,
        gpu_timing: FrameTiming,
    ) -> Self {
        let mut counted = BTreeSet::new();
        let frames = (frames.into_iter())
            .filter(|frame| counted.insert((frame.surface, frame.time.sequence)))
            .map(|frame| FrameRenderCpuTime {
                surface: frame.surface,
                sequence: frame.time.sequence,
                spent: frame.render_cpu,
            })
            .collect();
        Self { frames, gpu_timing }
    }

    #[must_use]
    pub fn labelled<'a>(&'a self, recording: &'a str) -> LabelledRenderCpuTimes<'a> {
        LabelledRenderCpuTimes {
            recording,
            times: self,
        }
    }

    fn summary(&self) -> Option<Summary> {
        let mut sorted: Vec<_> = (self.frames.iter())
            .map(|frame| frame.spent.without_readback())
            .collect();
        sorted.sort_unstable();
        let percentile = |percent: usize| {
            let rank = (percent * sorted.len()).div_ceil(100);
            sorted.get(rank.saturating_sub(1)).copied()
        };
        Some(Summary {
            median: percentile(50)?,
            tenth_percentile: percentile(10)?,
            ninetieth_percentile: percentile(90)?,
        })
    }

    fn gpu_timing(&self) -> &'static str {
        match self.gpu_timing {
            FrameTiming::Measured => "measured",
            FrameTiming::Off => "off",
        }
    }
}

impl fmt::Display for LabelledRenderCpuTimes<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { recording, times } = self;
        for frame in &times.frames {
            writeln!(
                formatter,
                "{recording}: surface {}, sequence {}: the render thread spent {} µs of CPU time, {} µs of it reading back pixels",
                frame.surface.get(),
                frame.sequence,
                frame.spent.total.as_micros(),
                frame.spent.readback.as_micros()
            )?;
        }
        let gpu_timing = times.gpu_timing();
        match times.summary() {
            Some(summary) => writeln!(
                formatter,
                "{recording}: CPU time the render thread spent per recorded frame, without readback: median {} µs, 10th percentile {} µs, 90th percentile {} µs (GPU timing {gpu_timing})",
                summary.median.as_micros(),
                summary.tenth_percentile.as_micros(),
                summary.ninetieth_percentile.as_micros()
            ),
            None => writeln!(
                formatter,
                "{recording}: the recording has no recorded frames (GPU timing {gpu_timing})"
            ),
        }
    }
}

#[cfg(test)]
mod tests;
