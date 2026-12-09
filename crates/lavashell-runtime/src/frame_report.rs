// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::frame::{
    FrameMetrics, FrameStage, FrameTime, GpuFrameTime, PresentationFlags, RenderStats,
    ThreadCpuClockError,
};
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::ViewStats;
use lavashell_renderer::DrawFailures;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct FrameReport {
    pub surface: SurfaceId,
    pub timing: FrameTime,
    pub stage: FrameStage,
    pub observed: Duration,
    pub presentation_time: Option<Duration>,
    pub presented_refresh: Option<Duration>,
    pub metrics: Option<FrameMetrics>,
    pub flags: Option<PresentationFlags>,
    pub submission: Option<Submission>,
}

#[derive(Clone, Debug)]
pub struct Submission {
    pub view_cpu_time: Result<Duration, ThreadCpuClockError>,
    pub render_cpu_time: Result<Duration, ThreadCpuClockError>,
    pub view: ViewStats,
    pub render: RenderStats,
    pub draw_failures: DrawFailures,
    pub scene: Option<u64>,
    pub gpu: Option<GpuFrameTime>,
}
