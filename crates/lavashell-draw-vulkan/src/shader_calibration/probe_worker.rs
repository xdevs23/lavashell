// SPDX-License-Identifier: GPL-3.0-only
mod probing;

use super::probe_scenes::{PROBE_FRAME, PROBE_SIDE, ProbeScene, ProbeSize};
use crate::frame_slots::FrameCompletion;
use crate::output_encode::OutputTexels;
use crate::pipelines::PipelineKey;
use crate::surface_state::created;
use crate::{VulkanDrawBackend, VulkanDrawError};
use ash::vk;
use lavashell_actor::{Actor, Closed, Flow, Merge, MergeEffect, Sender};
use lavashell_draw::{DrawError, ExecutionPlan};
use lavashell_draw_gpu::CostTable;
use lavashell_draw_shaders::Partition;
use lavashell_vulkan::{Commands, Device, GraphicsPipeline, Image, ImageDescription, RenderTarget};
use probing::{COMPILE_BUDGET, GPU_BUDGET, MEASURED_ROUNDS, ProbeFrame, Probing};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::TryFromIntError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) enum ProbeRequest {
    Tick,
    Prebuild {
        partition: Arc<Partition>,
        keys: Vec<PipelineKey>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ProbeRequestKind {
    Tick,
    Prebuild,
}

pub(crate) enum ProbeReply {
    Calibrated(CostTable),
    Prebuilt {
        partition: Arc<Partition>,
        pipelines: Vec<(PipelineKey, Arc<GraphicsPipeline>)>,
    },
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ProbeFailure {
    #[error("a probe frame cannot be drawn")]
    Draw(#[from] DrawError),
    #[error(
        "building the probe pipelines took {spent:?}, beyond the {COMPILE_BUDGET:?} a calibration may spend"
    )]
    CompileBudget { spent: Duration },
    #[error(
        "the GPU spent {spent:?} on probes before one measured round finished, beyond the {GPU_BUDGET:?} a calibration may spend"
    )]
    GpuBudget { spent: Duration },
    #[error(
        "a single probe frame took the GPU {spent:?}, beyond the {round_budget:?} budget of one measured round",
        round_budget = GPU_BUDGET / MEASURED_ROUNDS
    )]
    FrameBeyondRoundBudget { spent: Duration },
    #[error(
        "the slowest probe frame ({slowest_class:?} for a warm-up class, {slowest_staircase:?} for one staircase layer) cannot fit within the {frame_budget:?} per-frame budget"
    )]
    FrameBeyondBudget {
        slowest_class: Duration,
        slowest_staircase: Duration,
        frame_budget: Duration,
    },
    #[error(
        "one measured round would take the GPU {staircases:?} on its staircases alone, where \
         {left:?} of the {GPU_BUDGET:?} a calibration may spend are left"
    )]
    RoundBeyondBudget {
        staircases: Duration,
        left: Duration,
    },
    #[error(
        "one measured round would take the GPU {classes:?} on warm-up classes plus {staircases:?} on staircases, where even the smallest probe squares exceed the {left:?} left of {GPU_BUDGET:?}"
    )]
    ClassesBeyondBudget {
        classes: Duration,
        staircases: Duration,
        left: Duration,
    },
    #[error("the device times its frames but reported no time for a probe frame")]
    MissingTiming,
    #[error(
        "the device does not time its frames, and the probe did not wait for its frame to \
         finish, so the time of the frame is unknown"
    )]
    UnawaitedFrame,
    #[error("a probe frame was measured to take no time")]
    ZeroFrameTime,
    #[error("a probe pair has no sample from a finished round")]
    MissingSamples,
    #[error("a probe count or time is beyond the range of its type")]
    Range(#[from] TryFromIntError),
    #[error("the renderer that asked for the calibration is gone")]
    RendererGone(#[from] Closed),
}

const PROBE_TEXELS: OutputTexels = OutputTexels::Rgba8;
const PROBE_COLOR_SPACE: vk::ColorSpaceKHR = vk::ColorSpaceKHR::SRGB_NONLINEAR;
const PROBE_RESTING: vk::ImageLayout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;

struct ProbeSession {
    probing: Probing,
    target: RenderTarget,
    plans: HashMap<(ProbeScene, ProbeSize), ExecutionPlan>,
}

pub(crate) struct ProbeWorker {
    backend: VulkanDrawBackend,
    session: Option<ProbeSession>,
    replies: Sender<ProbeReply>,
    cancelled: Arc<AtomicBool>,
}

impl Merge for ProbeRequest {
    type Key = ProbeRequestKind;

    fn effect(&self) -> MergeEffect<Self::Key> {
        MergeEffect::Overwrites(match self {
            Self::Tick => ProbeRequestKind::Tick,
            Self::Prebuild { .. } => ProbeRequestKind::Prebuild,
        })
    }
}

impl Merge for ProbeReply {
    type Key = ();

    fn effect(&self) -> MergeEffect<Self::Key> {
        MergeEffect::Appends
    }
}

fn probe_target(device: &Arc<Device>) -> Result<RenderTarget, VulkanDrawError> {
    let image = created(Image::new(
        device,
        &ImageDescription {
            format: PROBE_TEXELS.format().format(),
            extent: vk::Extent2D {
                width: PROBE_SIDE,
                height: PROBE_SIDE,
            },
            usage: vk::ImageUsageFlags::COLOR_ATTACHMENT,
        },
    ))?;
    let mut recording = created(Commands::new(device).and_then(Commands::record))?;
    created(recording.discard(&image, PROBE_RESTING))?;
    let (submitted, target) = created((recording.finish()).and_then(|recorded| {
        recorded.submit_as_render_target(&image, PROBE_RESTING, PROBE_COLOR_SPACE)
    }))?;
    drop(created(submitted.reclaim())?);
    Ok(target)
}

impl ProbeSession {
    fn new(device: &Arc<Device>) -> Result<Self, DrawError> {
        Ok(Self {
            probing: Probing::new(),
            target: probe_target(device)?,
            plans: HashMap::new(),
        })
    }

    fn draw(
        &mut self,
        backend: &mut VulkanDrawBackend,
        frame: ProbeFrame,
    ) -> Result<Duration, ProbeFailure> {
        backend.route_by(Arc::new(frame.partition()));
        let size = self.probing.size();
        let plan = match self.plans.entry((frame.scene(), size)) {
            Entry::Occupied(planned) => planned.into_mut(),
            Entry::Vacant(missing) => missing.insert(frame.scene().plan(size)?),
        };
        let drawn = backend.draw_frame(&mut self.target, plan, FrameCompletion::Awaited)?;
        match drawn.completed.timings {
            Ok(timings) => (timings.finished.iter())
                .filter(|finished| finished.frame == timings.drawn)
                .flat_map(|finished| &finished.passes)
                .find(|pass| pass.label == PROBE_FRAME)
                .map(|pass| pass.elapsed)
                .ok_or(ProbeFailure::MissingTiming),
            Err(_untimed_frames_take_the_time_from_submission_until_finished) => {
                (drawn.submitted_until_finished).ok_or(ProbeFailure::UnawaitedFrame)
            }
        }
    }
}

impl ProbeWorker {
    pub(crate) fn start(
        backend: VulkanDrawBackend,
        replies: Sender<ProbeReply>,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Self, ProbeFailure> {
        let session = ProbeSession::new(&backend.resources.device)?;
        Ok(Self {
            backend,
            session: Some(session),
            replies,
            cancelled,
        })
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn probe_once(&mut self) -> Result<Flow, ProbeFailure> {
        if self.is_cancelled() {
            return Ok(Flow::Stop);
        }
        let Some(session) = &mut self.session else {
            return Ok(Flow::Continue);
        };
        let Some(frame) = session.probing.next_frame() else {
            return Ok(Flow::Continue);
        };
        let time = session.draw(&mut self.backend, frame)?;
        let building = self.backend.pipelines().time_spent_building();
        let Some(table) = session.probing.record(time, building)? else {
            return Ok(Flow::Continue);
        };
        if let Some(finished) = self.session.take() {
            self.backend.retire_surface(finished.target.key());
        }
        self.replies.push(ProbeReply::Calibrated(table))?;
        Ok(Flow::Continue)
    }

    fn prebuild(
        &mut self,
        partition: Arc<Partition>,
        keys: Vec<PipelineKey>,
    ) -> Result<Flow, ProbeFailure> {
        for &key in &keys {
            if self.is_cancelled() {
                return Ok(Flow::Stop);
            }
            self.backend.pipelines_mut().prepare([key])?;
        }
        let pipelines = self.backend.pipelines().built(keys);
        self.replies.push(ProbeReply::Prebuilt {
            partition,
            pipelines,
        })?;
        Ok(Flow::Continue)
    }
}

impl Actor for ProbeWorker {
    type Input = ProbeRequest;
    type Error = ProbeFailure;

    fn handle(&mut self, input: ProbeRequest) -> Result<Flow, ProbeFailure> {
        match input {
            ProbeRequest::Tick => self.probe_once(),
            ProbeRequest::Prebuild { partition, keys } => self.prebuild(partition, keys),
        }
    }
}

#[cfg(test)]
mod tests;
