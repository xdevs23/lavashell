// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::{BlendRoute, DualSourceBlending};
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::external_pipelines::{ExternalBuild, ExternalPipelines, ExternalRoute};
use crate::output_encode::OutputTexels;
use crate::pipeline_jobs::{PipelineJob, build_in_parallel};
use crate::programs::{BlurStep, Brushing, DECODE_ENTRY, ENCODE_ENTRY, Program, ProgramBrushing};
use crate::records::{BlurConstants, DecodeConstants, DrawConstants, EncodeConstants};
use crate::steps::Shading;
use crate::texture_sets::{TextureSet, TextureSets};
use lavashell_draw::{BlendMode, ProgramId, ProgramLayer};
use lavashell_vulkan::{
    AttachmentLayout, AttachmentLoad, Blend, ColorAttachment, ColorFormat, DescriptorBinding,
    DescriptorKind, DescriptorSetLayout, Device, GraphicsPipeline, PipelineCache, PipelineLayout,
    PushConstantRange, RenderPass, ShaderModule, ShaderStage, ShaderStages,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::Arc;

pub(crate) const WORKING_FORMAT: ColorFormat = ColorFormat::R16G16B16A16Sfloat;
pub(crate) const BLUR_FORMAT: ColorFormat = ColorFormat::R32G32B32A32Sfloat;

pub(crate) const LAYER_BINDING: u32 = 0;
pub(crate) const DESTINATION_BINDING: u32 = 1;
pub(crate) const MASK_BINDING: u32 = 2;
pub(crate) const IMAGE_BINDING: u32 = 3;

pub(crate) struct SetLayouts {
    pub(crate) frame: Arc<DescriptorSetLayout>,
    pub(crate) textures: TextureSets<Arc<DescriptorSetLayout>>,
    pub(crate) blur: Arc<DescriptorSetLayout>,
}

pub(crate) struct RenderPasses {
    pub(crate) loading: Arc<RenderPass>,
    pub(crate) clearing: Arc<RenderPass>,
}

#[derive(Clone)]
pub(crate) struct EncodePass {
    pub(crate) pass: Arc<RenderPass>,
    pub(crate) pipeline: Arc<GraphicsPipeline>,
}

pub(crate) struct Pipelines {
    cache: Arc<PipelineCache>,
    draw_constants: Vec<PushConstantRange>,
    external: ExternalPipelines,
    pub(crate) sets: SetLayouts,
    pub(crate) working: RenderPasses,
    pub(crate) blur_pass: Arc<RenderPass>,
    pub(crate) dual_source: DualSourceBlending,
    pub(crate) decode: Arc<GraphicsPipeline>,
    draws: HashMap<(Brushing, BlendRoute), Arc<GraphicsPipeline>>,
    blurs: HashMap<BlurStep, Arc<GraphicsPipeline>>,
    encodes: HashMap<OutputTexels, EncodePass>,
    programs: HashMap<(ProgramId, ProgramBrushing), Arc<GraphicsPipeline>>,
}

fn constant_bytes<Constants>() -> Result<NonZeroU32, VulkanDrawError> {
    let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
    let bytes = u32::try_from(size_of::<Constants>()).map_err(&out_of_range)?;
    NonZeroU32::try_from(bytes).map_err(out_of_range)
}

impl SetLayouts {
    pub(crate) fn new(device: &Arc<Device>) -> Result<Self, VulkanDrawError> {
        let create = VulkanDrawError::at(BackendStep::CreatePipelines);
        let all_stages = ShaderStages::new(ShaderStage::ALL);
        let fragment = ShaderStages::new([ShaderStage::Fragment]);
        let binding = |binding, kind, stages| DescriptorBinding {
            binding,
            kind,
            stages,
        };
        let storage = |at| binding(at, DescriptorKind::StorageBuffer, all_stages);
        let sampled = |at| binding(at, DescriptorKind::SampledImage, fragment);
        let layout = |bindings: &[DescriptorBinding]| DescriptorSetLayout::new(device, bindings);
        Ok(Self {
            frame: layout(&[storage(0), storage(1), storage(2), storage(3)]).map_err(&create)?,
            textures: TextureSets::try_build(|set| {
                let bindings: Vec<_> = set.bindings().iter().copied().map(sampled).collect();
                layout(&bindings).map_err(&create)
            })?,
            blur: layout(&[
                sampled(0),
                binding(1, DescriptorKind::StorageBuffer, fragment),
            ])
            .map_err(&create)?,
        })
    }
}

fn render_pass(
    device: &Arc<Device>,
    format: ColorFormat,
    load: AttachmentLoad,
) -> Result<Arc<RenderPass>, VulkanDrawError> {
    let attachment = ColorAttachment {
        format,
        load,
        final_layout: AttachmentLayout::ColorAttachment,
    };
    RenderPass::new(device, attachment).map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
}

type EncodePasses = (Arc<PipelineLayout>, Vec<(OutputTexels, Arc<RenderPass>)>);

fn encode_passes(device: &Arc<Device>, sets: &SetLayouts) -> Result<EncodePasses, VulkanDrawError> {
    let layout = PipelineLayout::new(
        device,
        vec![Arc::clone(&sets.textures[TextureSet::Layer])],
        vec![PushConstantRange {
            stages: ShaderStages::new([ShaderStage::Fragment]),
            offset: 0,
            size: constant_bytes::<EncodeConstants>()?,
        }],
    )
    .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?;
    let passes = (OutputTexels::ALL.into_iter())
        .filter(|texels| device.physical_device().renders_into(texels.format()))
        .map(|texels| {
            Ok((
                texels,
                render_pass(device, texels.format(), AttachmentLoad::Load)?,
            ))
        })
        .collect::<Result<Vec<_>, VulkanDrawError>>()?;
    Ok((layout, passes))
}

fn decode_pipeline(
    cache: &PipelineCache,
    sets: &SetLayouts,
    working: &Arc<RenderPass>,
) -> Result<Arc<GraphicsPipeline>, VulkanDrawError> {
    let device = cache.device();
    let layout = PipelineLayout::new(
        device,
        vec![Arc::clone(&sets.textures[TextureSet::Layer])],
        vec![PushConstantRange {
            stages: ShaderStages::new([ShaderStage::Fragment]),
            offset: 0,
            size: constant_bytes::<DecodeConstants>()?,
        }],
    )
    .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?;
    let stages = Stages::new(device, &Program::parse_decode()?, [DECODE_ENTRY])?;
    stages
        .job(working, &layout, DECODE_ENTRY, None)
        .build(cache)
}

fn program_stages(
    device: &Arc<Device>,
    programs: &ProgramLayer,
    dual_source: DualSourceBlending,
) -> Result<Vec<(ProgramId, Stages)>, VulkanDrawError> {
    let entries =
        ProgramBrushing::ALL.map(|brushing| brushing.fragment_entry(brushing.route(dual_source)));
    (programs.programs())
        .map(|(id, registered)| {
            let program = Program::parse_registered(id, registered.wgsl())?;
            Ok((id, Stages::new(device, &program, entries)?))
        })
        .collect()
}

struct Stages {
    vertex: ShaderModule,
    fragments: HashMap<&'static str, ShaderModule>,
}

impl Stages {
    fn new(
        device: &Arc<Device>,
        program: &Program,
        fragment_entries: impl IntoIterator<Item = &'static str>,
    ) -> Result<Self, VulkanDrawError> {
        let vertex = program.stage(device, ShaderStage::Vertex, program.vertex_entry())?;
        let fragments = (fragment_entries
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter())
        .map(|entry| Ok((entry, program.stage(device, ShaderStage::Fragment, entry)?)))
        .collect::<Result<_, VulkanDrawError>>()?;
        Ok(Self { vertex, fragments })
    }

    fn job<'stages>(
        &'stages self,
        pass: &'stages Arc<RenderPass>,
        layout: &'stages Arc<PipelineLayout>,
        entry: &'static str,
        blend: Option<Blend>,
    ) -> PipelineJob<'stages> {
        PipelineJob {
            pass,
            layout,
            vertex: &self.vertex,
            fragment: &self.fragments[entry],
            blend,
        }
    }
}

fn draw_routes(dual_source: DualSourceBlending) -> Vec<(Brushing, BlendRoute)> {
    let mut distinct = HashSet::new();
    (Brushing::ALL.into_iter())
        .flat_map(|brushing| {
            (BlendMode::ALL.iter()).flat_map(move |mode| {
                (brushing.coverages().iter())
                    .map(move |&coverage| (brushing, dual_source.route(*mode, coverage)))
            })
        })
        .filter(|route| distinct.insert(*route))
        .collect()
}

impl Pipelines {
    pub(crate) fn new(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
    ) -> Result<Self, VulkanDrawError> {
        let device = cache.device();
        let create = VulkanDrawError::at(BackendStep::CreatePipelines);
        let dual_source = DualSourceBlending::of(device);
        let sets = SetLayouts::new(device)?;
        let working = RenderPasses {
            loading: render_pass(device, WORKING_FORMAT, AttachmentLoad::Load)?,
            clearing: render_pass(device, WORKING_FORMAT, AttachmentLoad::Clear)?,
        };
        let blur_pass = render_pass(device, BLUR_FORMAT, AttachmentLoad::Load)?;
        let draw_constants = vec![PushConstantRange {
            stages: ShaderStages::new(ShaderStage::ALL),
            offset: 0,
            size: constant_bytes::<DrawConstants>()?,
        }];
        let draw_layout = |textures: Option<TextureSet>| {
            let set_layouts = std::iter::once(Arc::clone(&sets.frame))
                .chain(textures.map(|set| Arc::clone(&sets.textures[set])))
                .collect();
            PipelineLayout::new(device, set_layouts, draw_constants.clone()).map_err(&create)
        };
        let layouts = (std::iter::once(None).chain(TextureSet::ALL.map(Some)))
            .map(|textures| Ok((textures, draw_layout(textures)?)))
            .collect::<Result<HashMap<_, _>, VulkanDrawError>>()?;
        let blur_layout = PipelineLayout::new(
            device,
            vec![Arc::clone(&sets.blur)],
            vec![PushConstantRange {
                stages: ShaderStages::new([ShaderStage::Fragment]),
                offset: 0,
                size: constant_bytes::<BlurConstants>()?,
            }],
        )
        .map_err(&create)?;
        let (encode_layout, encode_passes) = encode_passes(device, &sets)?;
        let decode = decode_pipeline(cache, &sets, &working.loading)?;
        let routes = draw_routes(dual_source);
        let entry = |(brushing, route): &(Brushing, BlendRoute)| brushing.fragment_entry(*route);
        let draw_stages = Stages::new(device, &Program::parse_draw()?, routes.iter().map(entry))?;
        let blur_stages = Stages::new(
            device,
            &Program::parse_blur()?,
            BlurStep::ALL.map(BlurStep::fragment_entry),
        )?;
        let encode_stages = Stages::new(device, &Program::parse_encode()?, [ENCODE_ENTRY])?;
        let program_stages = program_stages(device, programs, dual_source)?;
        let draw_jobs = routes.iter().map(|route| {
            let layout = &layouts[&TextureSet::of(Shading::Built(route.0), route.1)];
            draw_stages.job(&working.loading, layout, entry(route), route.1.blend())
        });
        let blur_jobs = (BlurStep::ALL.into_iter())
            .map(|step| blur_stages.job(&blur_pass, &blur_layout, step.fragment_entry(), None));
        let encode_jobs = (encode_passes.iter())
            .map(|(_, pass)| encode_stages.job(pass, &encode_layout, ENCODE_ENTRY, None));
        let program_jobs = program_stages.iter().flat_map(|(id, stages)| {
            ProgramBrushing::ALL.map(|brushing| {
                let route = brushing.route(dual_source);
                let layout = &layouts[&TextureSet::of(Shading::Program(*id, brushing), route)];
                stages.job(
                    &working.loading,
                    layout,
                    brushing.fragment_entry(route),
                    route.blend(),
                )
            })
        });
        let jobs: Vec<_> = (draw_jobs.chain(blur_jobs))
            .chain(encode_jobs)
            .chain(program_jobs)
            .collect();
        let mut built = build_in_parallel(cache, &jobs)?.into_iter();
        let draws = routes.into_iter().zip(built.by_ref()).collect();
        let blurs = BlurStep::ALL.into_iter().zip(built.by_ref()).collect();
        let encodes = (encode_passes.into_iter().zip(built.by_ref()))
            .map(|((texels, pass), pipeline)| (texels, EncodePass { pass, pipeline }))
            .collect();
        let programs = (program_stages.iter())
            .flat_map(|(id, _)| ProgramBrushing::ALL.map(|brushing| (*id, brushing)))
            .zip(built)
            .collect();
        Ok(Self {
            cache: Arc::clone(cache),
            draw_constants,
            external: ExternalPipelines::default(),
            sets,
            working,
            blur_pass,
            dual_source,
            decode,
            draws,
            blurs,
            encodes,
            programs,
        })
    }

    pub(crate) fn run(
        &self,
        shading: Shading,
        route: BlendRoute,
    ) -> Result<&Arc<GraphicsPipeline>, VulkanDrawError> {
        Ok(match shading {
            Shading::Built(brushing) => &self.draws[&(brushing, route)],
            Shading::Program(program, brushing) => &self.programs[&(program, brushing)],
            Shading::External(brushing, sampling) => {
                self.external.pipeline((brushing, sampling, route))?
            }
        })
    }

    pub(crate) fn prepare_external(
        &mut self,
        routes: impl IntoIterator<Item = ExternalRoute>,
    ) -> Result<(), VulkanDrawError> {
        let build = ExternalBuild {
            cache: &self.cache,
            frame: &self.sets.frame,
            pass: &self.working.loading,
            constants: &self.draw_constants,
        };
        self.external.prepare(&build, routes)
    }

    pub(crate) const fn external(&self) -> &ExternalPipelines {
        &self.external
    }

    pub(crate) fn draws_program(&self, program: ProgramId) -> bool {
        self.programs
            .contains_key(&(program, ProgramBrushing::Shape))
    }

    pub(crate) fn blur(&self, step: BlurStep) -> &Arc<GraphicsPipeline> {
        &self.blurs[&step]
    }

    pub(crate) fn encode(&self, texels: OutputTexels) -> Option<&EncodePass> {
        self.encodes.get(&texels)
    }
}

#[cfg(test)]
mod tests;
