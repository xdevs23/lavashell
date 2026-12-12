// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebGpuDrawError;
use crate::frame_passes::{DrawBindings, PassPlanner, PlannedDraw, SourcedGroup, TRANSPARENT};
use crate::glyph_pages::SurfaceGlyphs;
use crate::pipelines::PipelineKey;
use crate::steps::{DrawRun, ExternalSampling, ImageTexture};
use crate::surface_state::SurfaceTextures;
use crate::texture_groups::{TextureGroups, TextureViews};
use crate::textures::{TargetTexture, texel_region};
use crate::uploaded_images::FrameImages;
use bytemuck::Zeroable;
use lavashell_draw::{PixelExtent, PixelRange};
use lavashell_draw_gpu::{
    BlurDraw, CopyOutside, DrawInputs, PassClear, PassLoad, RenderedPass, ScratchSlot,
    StepRecorder, draw_constants,
};
use lavashell_draw_shaders::BlurStep;
use lavashell_draw_shaders::records::DecodeConstants;
use lavashell_webgpu::{BindGroup, ClearColor, ColorLoad, TextureView};
use std::rc::Rc;

pub(crate) struct FrameTextures<'frame> {
    pub(crate) surface: &'frame SurfaceTextures,
    pub(crate) glyphs: &'frame SurfaceGlyphs,
    pub(crate) uploaded: &'frame FrameImages,
    pub(crate) blank: &'frame TargetTexture,
}

pub(crate) struct Recorder<'frame, 'planner> {
    planner: &'planner mut PassPlanner<'frame>,
    groups: TextureGroups<'frame>,
    textures: FrameTextures<'frame>,
    extent: PixelExtent,
}

type Inputs<'layer, 'frame> = DrawInputs<'layer, &'frame TextureView>;

fn clear_color([red, green, blue, alpha]: [f32; 4]) -> ClearColor {
    ClearColor {
        red: f64::from(red),
        green: f64::from(green),
        blue: f64::from(blue),
        alpha: f64::from(alpha),
    }
}

impl<'frame> StepRecorder for Recorder<'frame, '_> {
    type Sampling = ExternalSampling;
    type Image = &'frame TargetTexture;
    type View = &'frame TextureView;
    type Draw = PlannedDraw<'frame>;
    type Error = WebGpuDrawError;

    fn view_of(&self, image: &'frame TargetTexture) -> &'frame TextureView {
        &image.view
    }

    fn ready_to_sample(&mut self, _: &&'frame TextureView) -> Result<(), WebGpuDrawError> {
        Ok(())
    }

    fn copy_range(
        &mut self,
        source: &'frame TargetTexture,
        destination: &'frame TargetTexture,
        range: &PixelRange,
        _texture_copy_preserves_outside: CopyOutside,
    ) -> Result<(), WebGpuDrawError> {
        if let Some(region) = texel_region(range) {
            (self.planner).copy(&source.texture, &destination.texture, region);
        }
        Ok(())
    }

    fn scratch_view(&self, slot: ScratchSlot) -> Result<&'frame TextureView, WebGpuDrawError> {
        Ok(&self.textures.surface.scratch()?[slot.index()].view)
    }

    fn blur_pass(
        &mut self,
        step: BlurStep,
        source: &&'frame TextureView,
        slot: ScratchSlot,
        draws: &[BlurDraw<'_>],
    ) -> Result<(), WebGpuDrawError> {
        let mut planned = Vec::with_capacity(draws.len());
        for draw in draws {
            let region = texel_region(&draw.written)
                .ok_or_else(|| WebGpuDrawError::RegionWithoutPixels(draw.written.clone()))?;
            let bindings = DrawBindings::Sourced {
                group: SourcedGroup::Blur,
                source,
            };
            planned.push((self.planner).cover(
                PipelineKey::Blur(step),
                bindings,
                &draw.job.constants(draw.window, draw.destination_offset)?,
                region,
            )?);
        }
        if planned.is_empty() {
            return Ok(());
        }
        let target = self.scratch_view(slot)?;
        (self.planner).render(target, ColorLoad::Clear(TRANSPARENT), planned);
        Ok(())
    }

    fn prepare(
        &mut self,
        run: &DrawRun,
        inputs: Inputs<'_, 'frame>,
    ) -> Result<PlannedDraw<'frame>, WebGpuDrawError> {
        let scissor = texel_region(&run.scissor)
            .ok_or_else(|| WebGpuDrawError::RegionWithoutPixels(run.scissor.clone()))?;
        let constants = draw_constants(self.extent, run.mode, inputs.window)?;
        let textures = self.texture_group(run, &inputs)?;
        Ok(PlannedDraw::instances(
            self.planner.pipelines.run(run.shading, run.route)?,
            textures,
            self.planner.constants.push(&constants)?,
            scissor,
            run.instances.clone(),
        ))
    }

    fn render(
        &mut self,
        image: &'frame TargetTexture,
        RenderedPass { load, draws, .. }: RenderedPass<PlannedDraw<'frame>>,
    ) -> Result<(), WebGpuDrawError> {
        let (load, fill) = match load {
            PassLoad::ClearRenderArea(clear) => (ColorLoad::Clear(clear_color(clear.color)), None),
            PassLoad::Discard => (ColorLoad::Clear(TRANSPARENT), None),
            PassLoad::ClearRange(clear) => (ColorLoad::Keep, self.fill(&clear)?),
            PassLoad::Keep => (ColorLoad::Keep, None),
        };
        let draws = fill.into_iter().chain(draws).collect();
        self.planner.render(&image.view, load, draws);
        Ok(())
    }
}

impl<'frame, 'planner> Recorder<'frame, 'planner> {
    pub(crate) fn new(
        planner: &'planner mut PassPlanner<'frame>,
        textures: FrameTextures<'frame>,
        extent: PixelExtent,
    ) -> Self {
        let pipelines = planner.pipelines;
        Self {
            groups: TextureGroups::new(
                pipelines.device(),
                &pipelines.layouts().groups.textures,
                &textures.blank.view,
                &pipelines.layouts().linear_sampler,
            ),
            planner,
            textures,
            extent,
        }
    }

    fn texture_group(
        &mut self,
        run: &DrawRun,
        inputs: &Inputs<'_, 'frame>,
    ) -> Result<Option<Rc<BindGroup>>, WebGpuDrawError> {
        if !run.shading.samples_textures(run.route) {
            return Ok(None);
        }
        let textures = &self.textures;
        let mask = (run.mask)
            .map(|page| textures.glyphs.view(page))
            .transpose()?;
        let image = match &run.image {
            Some(ImageTexture::Uploaded(key)) => Some(&textures.uploaded.image(*key)?.view),
            Some(ImageTexture::Atlas(page)) => Some(textures.glyphs.view(*page)?),
            Some(ImageTexture::External { sampling, .. }) => match *sampling {},
            None => None,
        };
        let views = TextureViews {
            layer: inputs.layer.copied(),
            destination: inputs.destination,
            mask,
            image,
        };
        self.groups.group(views).map(Some)
    }

    fn fill(&mut self, clear: &PassClear) -> Result<Option<PlannedDraw<'frame>>, WebGpuDrawError> {
        let Some(scissor) = texel_region(&clear.range) else {
            return Ok(None);
        };
        let constants = DecodeConstants {
            clear: clear.color,
            ..DecodeConstants::zeroed()
        };
        let blank = DrawBindings::single_source(&self.textures.blank.view);
        self.planner
            .cover(PipelineKey::Fill, blank, &constants, scissor)
            .map(Some)
    }
}
