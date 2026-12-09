// SPDX-License-Identifier: GPL-3.0-only
use crate::BACKEND_NAME;
use crate::blank_texture::BlankTexture;
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_root::FrameRoot;
use crate::frame_slots::{FrameBindings, FrameCompletion, FrameSlots};
use crate::generation_releases::GenerationReleases;
use crate::glyph_pages::mask_staging;
use crate::instance_buffer::{DeviceInstanceSpace, reserve_space};
use crate::level_generation::{GeneratedLevels, RecordedPasses};
use crate::pipelines::{PipelineKey, Pipelines};
use crate::recorder::Recorder;
use crate::resources::GrowingBuffer;
use crate::sampled_state::SAMPLED;
use crate::shader_routing::ShaderRouting;
use crate::staged_uploads::{SpaceWrites, StagedUploads};
use crate::steps::{FrameData, Step};
use crate::surface_state::{ResidentTarget, SurfaceImages};
use crate::uploaded_images::{FrameImages, UploadedImages};
use ash::vk;
use lavashell_draw::{
    CompletedFrame, DrawError, ExecutionPlan, ExternalImageId, FrameCpuTime, FrameId, FrameMetrics,
    FramesInFlight, PassTimings, SubmissionTimes, ThreadCpuClockError, ThreadCpuStamp,
    UntimedPasses,
};
use lavashell_draw_gpu::{
    AtlasPage, BlurJob, FrameShading, PathTileCache, SurfacePacking, TimedSpan, ValidPixels,
};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_ids::IdCounter;
use lavashell_vulkan::ExternalSampling;
use lavashell_vulkan::{
    BoundExternalImage, Commands, Device, ExternalBindings, GpuTimer, Recorded, Recording,
    SpanEdge, TimestampClock,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct DrawResources {
    pub(crate) device: Arc<Device>,
    pub(crate) pipelines: Pipelines,
    pub(crate) routing: ShaderRouting,
    pass_clock: Result<TimestampClock, UntimedPasses>,
    frame: FrameData,
    frame_ids: IdCounter,
    images: UploadedImages,
    releases: GenerationReleases,
    blank: BlankTexture,
}

pub(crate) struct SurfaceFrame<'surface> {
    pub(crate) root: &'surface ResidentTarget,
    pub(crate) images: &'surface mut SurfaceImages,
    pub(crate) slots: &'surface mut FrameSlots,
    pub(crate) space: &'surface mut DeviceInstanceSpace,
    pub(crate) path_tiles: &'surface mut PathTileCache,
}

pub(crate) type FrameExternals = HashMap<ExternalImageId, BoundExternalImage>;

struct RecordingInputs<'frame> {
    commands: Commands,
    bindings: FrameBindings,
    externals: &'frame FrameExternals,
    timer: Option<Arc<GpuTimer>>,
    staged: &'frame StagedUploads,
    images: &'frame FrameImages,
}

pub(crate) struct DrawnFrame {
    pub(crate) completed: CompletedFrame,
    pub(crate) submitted_until_finished: Option<Duration>,
}

struct RecordedFrame {
    recorded: Recorded,
    passes: usize,
    draws: usize,
}

impl SurfaceFrame<'_> {
    fn start_packing(
        &mut self,
        device: &Device,
        progress: FramesInFlight,
    ) -> Result<SurfacePacking<'_, ExternalSampling, GrowingBuffer>, VulkanDrawError> {
        let atlas = (self.images.glyphs_mut()).start_frame(device, progress)?;
        self.space.start_frame();
        Ok(SurfacePacking {
            atlas,
            space: self.space,
            path_tiles: self.path_tiles,
        })
    }
}

impl DrawResources {
    pub(crate) fn new(
        pipelines: Pipelines,
        routing: ShaderRouting,
    ) -> Result<Self, VulkanDrawError> {
        let device = Arc::clone(pipelines.device());
        let pass_clock =
            (device.timestamp_clock()).map_err(|cause| UntimedPasses::DeviceWithoutTimestamps {
                backend: BACKEND_NAME,
                cause: Arc::new(ErasedFailure::of(cause)),
            });
        Ok(Self {
            blank: BlankTexture::new(&device)?,
            frame: FrameData::new(mask_staging(device.buffer_offset_alignment())?),
            pipelines,
            routing,
            device,
            pass_clock,
            frame_ids: IdCounter::default(),
            images: UploadedImages::default(),
            releases: GenerationReleases::default(),
        })
    }

    pub(crate) fn pass_timing(&self) -> Result<(), UntimedPasses> {
        (self.pass_clock.as_ref())
            .map(|_clock| ())
            .map_err(UntimedPasses::clone)
    }

    fn finished_timings(
        &self,
        drawn: FrameId,
        slots: &mut FrameSlots,
    ) -> Result<PassTimings, UntimedPasses> {
        self.pass_timing().map(|()| PassTimings {
            drawn,
            finished: slots.take_finished_timings(),
        })
    }

    pub(crate) fn draw(
        &mut self,
        plan: &ExecutionPlan,
        surface: &mut SurfaceFrame<'_>,
        mut root: FrameRoot<'_>,
        completion: FrameCompletion,
    ) -> Result<DrawnFrame, DrawError> {
        let start = ThreadCpuStamp::now();
        self.routing.start_frame(&mut self.pipelines);
        self.releases.join_finished()?;
        surface.slots.reclaim_finished()?;
        let progress = surface.slots.progress()?;
        let packed_surface = surface.start_packing(&self.device, progress)?;
        let inputs = root.inputs();
        let shading = FrameShading {
            dual_source: self.pipelines.shapes().dual_source,
            programs: &self.pipelines,
            routing: self.routing.pieces(),
        };
        (self.frame)
            .pack(plan, shading, inputs, packed_surface, progress)
            .map_err(VulkanDrawError::from)?;
        let externals = bound_externals(root.external.bindings(), &self.frame.external_uses)?;
        let (images, image_copies) = self.images.prepare(
            &self.device,
            &self.pipelines,
            surface.images.held(),
            &self.frame.image_uses,
            &mut self.frame.staged_bytes,
        )?;
        let decodes = self.frame.clear_over_host_pixels().is_some();
        let used = (frame_pipelines(&self.frame.steps))
            .chain(root.pipelines(plan, decodes))
            .chain(images.pipelines());
        self.pipelines.prepare(used)?;
        let offscreen = plan.offscreen_target_count();
        (surface.images).prepare(&self.device, &self.pipelines, offscreen, &self.frame.steps)?;
        let (commands, mut slot) = surface
            .slots
            .take(&self.device, &self.pipelines.shapes().sets)?;
        let space = reserve_space(surface.space, &self.device, self.frame.space_bytes())?;
        let bindings = slot.bind(
            &self.device,
            &self.pipelines,
            &self.frame,
            &space.buffer,
            self.blank.view(),
        )?;
        let mut copies =
            (surface.images.glyphs_mut()).prepare(&self.device, &self.frame.mask_uploads)?;
        copies.extend(image_copies);
        let space = SpaceWrites::new(space, &self.frame.space_writes);
        let staged = StagedUploads::new(
            slot.stage(&self.device, self.frame.staged_bytes.as_bytes())?,
            space,
            copies,
        );
        let generated = images.generate_levels(&self.device, &self.pipelines)?;
        let uploaded_bytes = self.frame.uploaded_bytes() + images.level_staged_bytes();
        let drawn =
            FrameId::numbered((self.frame_ids.next_id()).map_err(VulkanDrawError::NumberFrame)?);
        let timer = match &self.pass_clock {
            Ok(clock) => slot.time(drawn, clock, &self.frame.timed_spans)?,
            Err(_untimed_frames_carry_the_reason) => None,
        };
        let prepared = ThreadCpuStamp::now();
        let inputs = RecordingInputs {
            commands,
            bindings,
            externals: &externals,
            timer,
            staged: &staged,
            images: &images,
        };
        let frame = self.record(plan, surface, &mut root, inputs)?;
        let submitting = Instant::now();
        let submitted = root.submit(frame.recorded)?;
        surface.images.glyphs_mut().commit_frame();
        self.images.publish(&images);
        (surface.images.held_mut()).commit_frame(images.images(), progress);
        surface.space.commit_frame();
        let submitted_at = ThreadCpuStamp::now();
        (surface.slots).finish(submitted, slot, completion)?;
        let submitted_until_finished =
            (completion == FrameCompletion::Awaited).then(|| submitting.elapsed());
        (self.routing).frame_submitted(&self.pipelines, surface.slots.finished_a_frame());
        let generated_passes =
            (generated.as_ref()).map_or_else(RecordedPasses::default, GeneratedLevels::recorded);
        if let Some(generated) = generated {
            self.releases.release_once_finished(generated)?;
        }
        let metrics = FrameMetrics {
            pass_count: frame.passes + generated_passes.passes,
            draw_calls: frame.draws + generated_passes.draws,
            uploaded_bytes,
            cpu_time: frame_cpu_time([start, prepared, submitted_at, ThreadCpuStamp::now()]),
        };
        Ok(DrawnFrame {
            completed: CompletedFrame {
                metrics,
                timings: self.finished_timings(drawn, surface.slots),
            },
            submitted_until_finished,
        })
    }

    fn record(
        &self,
        plan: &ExecutionPlan,
        surface: &SurfaceFrame<'_>,
        root: &mut FrameRoot<'_>,
        inputs: RecordingInputs<'_>,
    ) -> Result<RecordedFrame, DrawError> {
        let RecordingInputs {
            commands,
            bindings,
            externals,
            timer,
            staged,
            images,
        } = inputs;
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        let mut recording = commands.record().map_err(&record)?;
        (recording.track_resident(surface.root.resident())).map_err(&record)?;
        root.track(&mut recording).map_err(&record)?;
        surface.images.track(&mut recording)?;
        let uploaded_pages =
            (self.frame.mask_uploads.iter()).map(|upload| AtlasPage::of(&upload.slot));
        let read_pages = (self.frame.steps.iter())
            .flat_map(Step::runs)
            .filter_map(|run| run.mask);
        (surface.images.glyphs()).track_pages(&mut recording, uploaded_pages.chain(read_pages))?;
        images.track(&mut recording)?;
        for bound in externals.values() {
            (recording.track_resident(bound.image()))
                .and_then(|()| recording.transition(bound.image().image(), SAMPLED))
                .map_err(&record)?;
        }
        self.blank.track(&mut recording)?;
        staged.record(&mut recording)?;
        if let Some(timer) = &timer {
            (recording.reset_timer(timer)).map_err(VulkanDrawError::at(BackendStep::TimePasses))?;
        }
        let extent = plan.extent();
        let targets: Vec<_> = std::iter::once(surface.root.target())
            .chain(surface.images.offscreen())
            .collect();
        let decoded = self.frame.clear_over_host_pixels();
        if let Some((target, clear)) = decoded {
            root.decode(&mut recording, &self.pipelines, targets[target], clear)?;
        }
        let mut recorder = Recorder {
            recording: &mut recording,
            pipelines: &self.pipelines,
            bindings,
            valid: ValidPixels::none(targets.len()),
            targets,
            images: &*surface.images,
            uploaded: images,
            externals,
            extent: vk::Extent2D {
                width: extent.width(),
                height: extent.height(),
            },
            passes: 0,
            draws: 0,
        };
        let spans = &self.frame.timed_spans;
        for (index, step) in self.frame.steps.iter().enumerate() {
            stamp_spans(
                recorder.recording,
                timer.as_ref(),
                spans,
                index,
                SpanEdge::Start,
            )?;
            recorder.record(step)?;
            stamp_spans(
                recorder.recording,
                timer.as_ref(),
                spans,
                index + 1,
                SpanEdge::End,
            )?;
        }
        let (mut passes, mut draws) = (recorder.passes, recorder.draws);
        if decoded.is_some() {
            passes += 1;
            draws += 1;
        }
        if let Some(_encoded_region) =
            root.encode(&mut recording, &self.pipelines, surface.root, plan)?
        {
            passes += 1;
            draws += 1;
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

fn bound_externals(
    bindings: &ExternalBindings,
    uses: &[ExternalImageId],
) -> Result<FrameExternals, DrawError> {
    (uses.iter())
        .map(|image| {
            let bound = (bindings.get(image))
                .ok_or_else(|| DrawError::UnboundExternalImage(image.clone()))?;
            Ok((image.clone(), bound.clone()))
        })
        .collect()
}

fn frame_pipelines(steps: &[Step]) -> impl Iterator<Item = PipelineKey> + '_ {
    steps.iter().flat_map(|step| {
        let runs = (step.runs().into_iter()).map(|run| PipelineKey::of_run(run.shading, run.route));
        let blurs = (step.blurs().into_iter())
            .flat_map(BlurJob::steps)
            .map(|&blur| PipelineKey::Blur(blur));
        let copies = (step.copy_passes() > 0).then_some(PipelineKey::Copy);
        runs.chain(blurs).chain(copies)
    })
}

fn stamp_spans(
    recording: &mut Recording,
    timer: Option<&Arc<GpuTimer>>,
    spans: &[TimedSpan],
    boundary: usize,
    edge: SpanEdge,
) -> Result<(), VulkanDrawError> {
    let Some(timer) = timer else {
        return Ok(());
    };
    for (span, timed) in (0..).zip(spans) {
        let at = match edge {
            SpanEdge::Start => timed.steps.start,
            SpanEdge::End => timed.steps.end,
        };
        if at == boundary {
            (recording.stamp_timer(timer, span, edge))
                .map_err(VulkanDrawError::at(BackendStep::TimePasses))?;
        }
    }
    Ok(())
}

fn frame_cpu_time(
    [start, prepared, submitted, finished]: [Result<ThreadCpuStamp, ThreadCpuClockError>; 4],
) -> Result<FrameCpuTime, ThreadCpuClockError> {
    let (start, prepared, submitted) = (start?, prepared?, submitted?);
    Ok(FrameCpuTime {
        total: start.until(finished?),
        submission: Some(SubmissionTimes {
            prepare: start.until(prepared),
            record_and_submit: prepared.until(submitted),
        }),
    })
}

#[cfg(test)]
mod tests;
