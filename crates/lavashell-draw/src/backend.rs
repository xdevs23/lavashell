// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::{OutputColorSpace, PixelBuffer};
use crate::image::WorkingImage;
use crate::planner::ExecutionPlan;
use crate::timing::{PassTimings, UntimedPasses};
use lavashell_ids::SurfaceKey;
use lavashell_store::{
    ContenderLayer, ContenderRank, ProbeOutcome, Selected, SelectionError, Store,
};
use lavashell_thread_cpu_clock::ThreadCpuClockError;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadbackRequest {
    None,
    WorkingPixels,
    OutputPixels,
    WorkingAndOutputPixels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmissionTimes {
    pub prepare: Duration,
    pub record_and_submit: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameCpuTime {
    pub total: Duration,
    pub submission: Option<SubmissionTimes>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameMetrics {
    pub pass_count: usize,
    pub draw_calls: usize,
    pub uploaded_bytes: usize,
    pub cpu_time: Result<FrameCpuTime, ThreadCpuClockError>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReadbackPixels {
    None,
    Working(WorkingImage),
    Output(PixelBuffer),
    WorkingAndOutput {
        working: WorkingImage,
        output: PixelBuffer,
    },
}

impl ReadbackPixels {
    #[must_use]
    pub const fn working(&self) -> Option<&WorkingImage> {
        match self {
            Self::Working(working) | Self::WorkingAndOutput { working, .. } => Some(working),
            Self::None | Self::Output(_) => None,
        }
    }

    #[must_use]
    pub const fn output(&self) -> Option<&PixelBuffer> {
        match self {
            Self::Output(output) | Self::WorkingAndOutput { output, .. } => Some(output),
            Self::None | Self::Working(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CompletedFrame {
    pub metrics: FrameMetrics,
    pub readback: ReadbackPixels,
    pub timings: Result<PassTimings, UntimedPasses>,
}

pub trait CanvasBackend<Target>: Send {
    fn name(&self) -> &'static str;

    fn pass_timing(&self) -> Result<(), UntimedPasses>;

    fn execute_plan(
        &mut self,
        target: &mut Target,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError>;

    fn retire(&mut self, surface: &SurfaceKey);
}

pub trait SurfaceBackend<Target, SurfaceFormat>: CanvasBackend<Target> {
    fn surface_encoding(&self, format: SurfaceFormat) -> Option<OutputColorSpace>;
}

pub type BackendFactory<Backend> =
    Arc<dyn Fn(&Store, &Store) -> ProbeOutcome<Box<Backend>, DrawError> + Send + Sync>;

pub type SelectedBackend<Backend> = Selected<Box<Backend>, DrawError>;

pub type BackendLayer<Backend> = ContenderLayer<BackendFactory<Backend>>;

pub fn register_backend<Backend: ?Sized + 'static>(
    registered: &mut Store,
    name: &'static str,
    rank: ContenderRank,
    factory: BackendFactory<Backend>,
) {
    BackendLayer::register(registered, name, rank, factory);
}

pub fn select_backend<Backend: ?Sized + 'static>(
    registered: &Store,
    offered: &Store,
) -> Result<SelectedBackend<Backend>, SelectionError<DrawError>> {
    BackendLayer::<Backend>::select_from(registered, |factory| factory(registered, offered))
}
