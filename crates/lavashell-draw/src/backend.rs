// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::PixelBuffer;
use crate::image::WorkingImage;
use crate::planner::ExecutionPlan;
use lavashell_store::{
    ContenderLayer, ContenderRank, ProbeOutcome, Selected, SelectionError, Store, SurfaceKey,
};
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
    pub fence_wait: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameMetrics {
    pub pass_count: usize,
    pub draw_calls: usize,
    pub uploaded_bytes: usize,
    pub cpu_time: Duration,
    pub submission: Option<SubmissionTimes>,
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
}

pub trait CanvasBackend<Target>: Send {
    fn name(&self) -> &'static str;

    fn execute_plan(
        &mut self,
        target: &mut Target,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError>;

    fn retire(&mut self, surface: SurfaceKey);
}

pub type BackendFactory<Target> =
    Arc<dyn Fn(&Store) -> ProbeOutcome<Box<dyn CanvasBackend<Target>>, DrawError> + Send + Sync>;

pub type SelectedBackend<Target> = Selected<Box<dyn CanvasBackend<Target>>, DrawError>;

pub type BackendLayer<Target> = ContenderLayer<BackendFactory<Target>>;

pub fn register_backend<Target: 'static>(
    registered: &mut Store,
    name: &'static str,
    rank: ContenderRank,
    factory: BackendFactory<Target>,
) {
    BackendLayer::register(registered, name, rank, factory);
}

pub fn select_backend<Target: 'static>(
    registered: &Store,
    offered: &Store,
) -> Result<SelectedBackend<Target>, SelectionError<DrawError>> {
    BackendLayer::<Target>::select_from(registered, |factory| factory(offered))
}
