// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_root::{FrameRoot, texel_bytes};
use crate::frame_slots::{FrameBindings, FrameSlots};
use crate::packing::FrameData;
use crate::pipelines::Pipelines;
use crate::recorder::{Recorder, copy_region};
use crate::surface_state::{SurfaceImages, TargetImage};
use ash::vk;
use lavashell_draw::{
    CompletedFrame, DrawError, ExecutionPlan, FrameMetrics, PixelRange, SubmissionTimes,
};
use lavashell_vulkan::{Buffer, Commands, Device, PipelineCache, Recorded, RenderTarget};
use std::sync::Arc;
use std::time::Instant;

pub(crate) struct DrawResources {
    pub(crate) device: Arc<Device>,
    pub(crate) pipelines: Pipelines,
    frame: FrameData,
}

pub(crate) struct SurfaceFrame<'surface> {
    pub(crate) root: &'surface TargetImage,
    pub(crate) images: &'surface mut SurfaceImages,
    pub(crate) slots: &'surface mut FrameSlots,
    pub(crate) target: &'surface mut RenderTarget,
}

struct RecordedFrame {
    recorded: Recorded,
    passes: usize,
    draws: usize,
}

impl DrawResources {
    pub(crate) fn new(cache: &PipelineCache) -> Result<Self, VulkanDrawError> {
        Ok(Self {
            device: Arc::clone(cache.device()),
            pipelines: Pipelines::new(cache)?,
            frame: FrameData::default(),
        })
    }

    pub(crate) fn draw(
        &mut self,
        plan: &ExecutionPlan,
        surface: &mut SurfaceFrame<'_>,
        root: FrameRoot<'_>,
    ) -> Result<CompletedFrame, DrawError> {
        let start = Instant::now();
        self.frame.pack(plan, self.pipelines.dual_source)?;
        let offscreen = plan.offscreen_target_count();
        (surface.images).prepare(&self.device, &self.pipelines, offscreen, &self.frame.steps)?;
        let (commands, mut slot) = surface.slots.take(&self.device, &self.pipelines.sets)?;
        let bindings = slot.bind(&self.device, &self.frame)?;
        let readback = (root.readback_range(plan)?)
            .map(|range| {
                let bytes = texel_bytes(range.pixel_count())?;
                Ok::<_, VulkanDrawError>((slot.readback(&self.device, bytes)?, range))
            })
            .transpose()?;
        let uploaded_bytes = self.frame.uploaded_bytes();
        let prepared = Instant::now();
        let frame = self.record(plan, surface, commands, bindings, readback.as_ref())?;
        let submitted = (frame.recorded)
            .submit_with_render_target(&mut *surface.target)
            .map_err(VulkanDrawError::at(BackendStep::SubmitFrame))?;
        let submitted_at = Instant::now();
        let finished = if readback.is_some() {
            surface.slots.completed(submitted, slot)?;
            Instant::now()
        } else {
            surface.slots.submitted(submitted, slot);
            submitted_at
        };
        let metrics = FrameMetrics {
            pass_count: frame.passes,
            draw_calls: frame.draws,
            uploaded_bytes,
            cpu_time: finished - start,
            submission: Some(SubmissionTimes {
                prepare: prepared - start,
                record_and_submit: submitted_at - prepared,
                fence_wait: finished - submitted_at,
            }),
        };
        let readback = (readback.as_ref()).map(|(buffer, range)| (&**buffer, range));
        root.complete(plan.extent(), metrics, readback)
    }

    fn record(
        &self,
        plan: &ExecutionPlan,
        surface: &SurfaceFrame<'_>,
        commands: Commands,
        bindings: FrameBindings,
        readback: Option<&(Arc<Buffer>, PixelRange)>,
    ) -> Result<RecordedFrame, VulkanDrawError> {
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        let mut recording = commands.record().map_err(&record)?;
        recording
            .track_render_target(surface.target)
            .map_err(&record)?;
        surface.images.discard(&mut recording)?;
        let extent = plan.extent();
        let offscreen = surface.images.offscreen();
        let mut recorder = Recorder {
            recording: &mut recording,
            pipelines: &self.pipelines,
            bindings,
            targets: std::iter::once(surface.root).chain(offscreen).collect(),
            images: &*surface.images,
            valid: vec![None; offscreen.len() + 1],
            extent: vk::Extent2D {
                width: extent.width(),
                height: extent.height(),
            },
            passes: 0,
            draws: 0,
        };
        for step in &self.frame.steps {
            recorder.record(step)?;
        }
        let (passes, draws) = (recorder.passes, recorder.draws);
        let readback = readback.and_then(|(buffer, range)| Some((buffer, copy_region(range)?)));
        if let Some((buffer, region)) = readback {
            recording
                .copy_image_to_buffer(surface.root.image(), buffer, region)
                .map_err(VulkanDrawError::at(BackendStep::ReadBackPixels))?;
        }
        Ok(RecordedFrame {
            recorded: recording
                .finish()
                .map_err(VulkanDrawError::at(BackendStep::SubmitFrame))?,
            passes,
            draws,
        })
    }
}
