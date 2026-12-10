// SPDX-License-Identifier: GPL-3.0-only
use crate::draw::FrameExternals;
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_slots::FrameBindings;
use crate::frame_texture_sets::{SampledImage, TextureLayout, TextureViews};
use crate::pipelines::{PipelineKey, Pipelines};
use crate::sampled_state::SAMPLED;
use crate::steps::{DrawRun, ImageTexture};
use crate::surface_state::{ScratchTarget, SurfaceImages, TargetImage};
use crate::target_copy::CopyPass;
use crate::uploaded_images::FrameImages;
use ash::vk;
use lavashell_draw::{PixelExtent, PixelRange};
use lavashell_draw_gpu::{
    BlurJob, BlurPass, BlurSourceWindow, CopyOutside, DrawInputs, PassLoad, RenderedPass,
    ScratchSlot, StepRecorder, covering, draw_constants, signed_coordinate,
};
use lavashell_draw_shaders::records::DrawConstants;
use lavashell_draw_shaders::{COVER_TRIANGLE_VERTICES, INSTANCE_QUAD_VERTICES, ShaderResource};
use lavashell_vulkan::{
    DescriptorSet, ExternalSampling, GraphicsPipeline, ImageView, Recording, SampledLayout,
    ShaderStage,
};
use std::sync::Arc;

pub(crate) struct Recorder<'frame> {
    pub(crate) recording: &'frame mut Recording,
    pub(crate) pipelines: &'frame Pipelines,
    pub(crate) bindings: FrameBindings,
    pub(crate) images: &'frame SurfaceImages,
    pub(crate) uploaded: &'frame FrameImages,
    pub(crate) externals: &'frame FrameExternals,
    pub(crate) extent: PixelExtent,
    pub(crate) passes: usize,
    pub(crate) draws: usize,
}

type Inputs<'layer> = DrawInputs<'layer, Arc<ImageView>>;

pub(crate) struct PreparedDraw {
    pipeline: Arc<GraphicsPipeline>,
    sets: Vec<Arc<DescriptorSet>>,
    constants: DrawConstants,
    instances: std::ops::Range<u32>,
    scissor: vk::Rect2D,
}

fn signed(value: u32) -> Result<i32, VulkanDrawError> {
    Ok(signed_coordinate(value)?)
}

pub(crate) fn written_area(range: &PixelRange) -> Result<Option<vk::Rect2D>, VulkanDrawError> {
    covering([range]).as_ref().map(rect_of).transpose()
}

pub(crate) fn rect_of(range: &PixelRange) -> Result<vk::Rect2D, VulkanDrawError> {
    Ok(vk::Rect2D {
        offset: vk::Offset2D {
            x: signed(range.columns.start)?,
            y: signed(range.rows.start)?,
        },
        extent: vk::Extent2D {
            width: range.columns.end.saturating_sub(range.columns.start),
            height: range.rows.end.saturating_sub(range.rows.start),
        },
    })
}

impl<'frame> StepRecorder for Recorder<'frame> {
    type Sampling = ExternalSampling;
    type Image = &'frame TargetImage;
    type View = Arc<ImageView>;
    type Draw = PreparedDraw;
    type Error = VulkanDrawError;

    fn view_of(&self, image: &'frame TargetImage) -> Arc<ImageView> {
        Arc::clone(image.view())
    }

    fn ready_to_sample(&mut self, view: &Arc<ImageView>) -> Result<(), VulkanDrawError> {
        Self::recorded(self.recording.transition(view.image(), SAMPLED))
    }

    fn copy_range(
        &mut self,
        source: &'frame TargetImage,
        destination: &'frame TargetImage,
        range: &PixelRange,
        outside: CopyOutside,
    ) -> Result<(), VulkanDrawError> {
        let Some(area) = written_area(range)? else {
            return Ok(());
        };
        let mut copy = CopyPass {
            pipeline: self.pipelines.pipeline(PipelineKey::Copy)?,
            sets: &mut self.bindings.textures,
        };
        self.passes += 1;
        self.draws += 1;
        copy.record(self.recording, source, destination, area, outside)
    }

    fn scratch_view(&self, slot: ScratchSlot) -> Result<Arc<ImageView>, VulkanDrawError> {
        let target = &self.scratch()?[slot.index()];
        Ok(Arc::clone(target.framebuffer().view()))
    }

    fn blur_pass(
        &mut self,
        pass: &BlurPass,
        source: &Arc<ImageView>,
        window: BlurSourceWindow,
        slot: ScratchSlot,
        job: &BlurJob,
    ) -> Result<(), VulkanDrawError> {
        let bind = VulkanDrawError::at(BackendStep::BindFrameData);
        let mut set = self.bindings.blur.allocate()?;
        let source_image = ShaderResource::SourceImage.binding().binding;
        (set.write_sampled_image(source_image, source, SampledLayout::ShaderReadOnly))
            .map_err(&bind)?;
        (set.write_storage_buffer(
            ShaderResource::SourceWords.binding().binding,
            &self.bindings.words,
        ))
        .map_err(&bind)?;
        (set.write_sampler(
            ShaderResource::SourceSampler.binding().binding,
            &self.pipelines.shapes().linear_sampler,
        ))
        .map_err(bind)?;
        let set = Arc::new(set);
        let constants = job.constants(window)?;
        let target = Arc::clone(self.scratch()?[slot.index()].framebuffer());
        let pipeline = self.pipelines.pipeline(PipelineKey::Blur(pass.step))?;
        let scissor = rect_of(&pass.written)?;
        let area = Self::recorded(target.aligned_area(scissor))?;
        self.passes += 1;
        self.draws += 1;
        Self::recorded(
            self.recording
                .record_render_pass_over(&target, area, |pass| {
                    pass.set_scissor(scissor)?;
                    pass.bind_pipeline(pipeline)?;
                    pass.bind_descriptor_sets(&[&set])?;
                    pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(&constants))?;
                    pass.draw(COVER_TRIANGLE_VERTICES, 1, 0)
                }),
        )
    }

    fn prepare(
        &mut self,
        run: &DrawRun,
        inputs: Inputs<'_>,
    ) -> Result<PreparedDraw, VulkanDrawError> {
        let constants = draw_constants(self.extent, run.mode, inputs.window)?;
        let sets = std::iter::once(Arc::clone(&self.bindings.frame_set))
            .chain(self.texture_set(run, &inputs)?)
            .collect();
        Ok(PreparedDraw {
            pipeline: Arc::clone(self.pipelines.run(run.shading, run.route)?),
            sets,
            constants,
            instances: run.instances.clone(),
            scissor: rect_of(&run.scissor)?,
        })
    }

    fn render(
        &mut self,
        image: &'frame TargetImage,
        RenderedPass {
            load,
            draws,
            written,
        }: RenderedPass<PreparedDraw>,
    ) -> Result<(), VulkanDrawError> {
        let area = rect_of(&written)?;
        self.passes += 1;
        self.draws += draws.len();
        let (cleared_area, attachment_clear) = match &load {
            PassLoad::ClearRenderArea(clear) => (Some(clear.color), None),
            PassLoad::ClearRange(clear) => (None, Some((clear.color, rect_of(&clear.range)?))),
            PassLoad::Keep => (None, None),
        };
        let draw_all = |pass: &mut lavashell_vulkan::RenderPassRecording<'_>| {
            if let Some((color, rect)) = attachment_clear {
                pass.clear_attachment(color, rect)?;
            }
            for draw in &draws {
                pass.set_scissor(draw.scissor)?;
                pass.bind_pipeline(&draw.pipeline)?;
                let sets: Vec<&Arc<DescriptorSet>> = draw.sets.iter().collect();
                pass.bind_descriptor_sets(&sets)?;
                pass.push_constants(ShaderStage::Vertex, bytemuck::bytes_of(&draw.constants))?;
                let count = draw.instances.end - draw.instances.start;
                pass.draw(INSTANCE_QUAD_VERTICES, count, draw.instances.start)?;
            }
            Ok(())
        };
        Self::recorded(if let Some(color) = cleared_area {
            let clearing = image.clearing();
            let area = Self::recorded(clearing.aligned_area(area))?;
            (self.recording).record_cleared_render_pass_over(clearing, area, color, draw_all)
        } else {
            let loading = image.loading();
            let area = Self::recorded(loading.aligned_area(area))?;
            (self.recording).record_render_pass_over(loading, area, draw_all)
        })
    }
}

impl Recorder<'_> {
    fn recorded<T>(result: Result<T, lavashell_vulkan::Error>) -> Result<T, VulkanDrawError> {
        result.map_err(VulkanDrawError::at(BackendStep::RecordFrame))
    }

    fn texture_set(
        &mut self,
        run: &DrawRun,
        inputs: &Inputs<'_>,
    ) -> Result<Option<Arc<DescriptorSet>>, VulkanDrawError> {
        let Some(layout) = TextureLayout::of(run) else {
            return Ok(None);
        };
        let (images, uploaded, externals) = (self.images, self.uploaded, self.externals);
        let mask = (run.mask)
            .map(|page| images.glyphs().view(page))
            .transpose()?;
        let image = match &run.image {
            Some(ImageTexture::Uploaded(image)) => {
                Some(SampledImage::Uploaded(uploaded.view(*image)?))
            }
            Some(ImageTexture::Atlas(page)) => {
                Some(SampledImage::Uploaded(images.glyphs().view(*page)?))
            }
            Some(ImageTexture::External { image, .. }) => {
                let bound = (externals.get(image)).ok_or_else(|| {
                    VulkanDrawError::ExternalImageNotHeld {
                        image: image.clone(),
                    }
                })?;
                Some(SampledImage::External(bound.view()))
            }
            None => None,
        };
        let views = TextureViews {
            layer: inputs.layer,
            mask,
            image,
            destination: inputs.destination.as_ref(),
        };
        self.bindings.textures.set(layout, &views).map(Some)
    }

    fn scratch(&self) -> Result<&[ScratchTarget; 2], VulkanDrawError> {
        self.images
            .scratch()
            .ok_or(VulkanDrawError::BlurWithoutScratch)
    }
}
