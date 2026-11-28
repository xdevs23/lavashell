// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::{BlendRoute, DualSourceBlending};
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::pipeline_jobs::{PipelineJob, build_in_parallel};
use crate::programs::{BlurStep, Brushing, Program, ShaderProgram};
use crate::records::{BlurConstants, DrawConstants};
use crate::texture_sets::{TextureSet, TextureSets};
use lavashell_draw::BlendMode;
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

pub(crate) struct SetLayouts {
    pub(crate) frame: Arc<DescriptorSetLayout>,
    pub(crate) textures: TextureSets<Arc<DescriptorSetLayout>>,
    pub(crate) blur: Arc<DescriptorSetLayout>,
}

pub(crate) struct RenderPasses {
    pub(crate) loading: Arc<RenderPass>,
    pub(crate) clearing: Arc<RenderPass>,
}

pub(crate) struct Pipelines {
    pub(crate) sets: SetLayouts,
    pub(crate) working: RenderPasses,
    pub(crate) blur_pass: Arc<RenderPass>,
    pub(crate) dual_source: DualSourceBlending,
    draws: HashMap<(Brushing, BlendMode), Arc<GraphicsPipeline>>,
    blurs: HashMap<BlurStep, Arc<GraphicsPipeline>>,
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
            frame: layout(&[storage(0), storage(1), storage(2)]).map_err(&create)?,
            textures: TextureSets {
                layer: layout(&[sampled(LAYER_BINDING)]).map_err(&create)?,
                destination: layout(&[sampled(DESTINATION_BINDING)]).map_err(&create)?,
                layer_and_destination: layout(&[
                    sampled(LAYER_BINDING),
                    sampled(DESTINATION_BINDING),
                ])
                .map_err(&create)?,
            },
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

struct Stages {
    vertex: ShaderModule,
    fragments: HashMap<&'static str, ShaderModule>,
}

impl Stages {
    fn new(
        device: &Arc<Device>,
        program: ShaderProgram,
        fragment_entries: impl IntoIterator<Item = &'static str>,
    ) -> Result<Self, VulkanDrawError> {
        let program = Program::parse(program)?;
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

impl Pipelines {
    pub(crate) fn new(cache: &PipelineCache) -> Result<Self, VulkanDrawError> {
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
        let modes = || {
            (Brushing::ALL.into_iter())
                .flat_map(|brushing| BlendMode::ALL.iter().map(move |mode| (brushing, *mode)))
        };
        let mut distinct = HashSet::new();
        let routes: Vec<(Brushing, BlendRoute)> = modes()
            .map(|(brushing, mode)| (brushing, dual_source.route(mode)))
            .filter(|route| distinct.insert(*route))
            .collect();
        let entry = |(brushing, route): &(Brushing, BlendRoute)| brushing.fragment_entry(*route);
        let draw_stages = Stages::new(device, ShaderProgram::Draw, routes.iter().map(entry))?;
        let blur_stages = Stages::new(
            device,
            ShaderProgram::Blur,
            BlurStep::ALL.map(BlurStep::fragment_entry),
        )?;
        let draw_jobs = routes.iter().map(|route| {
            let layout = &layouts[&TextureSet::of(route.0, route.1)];
            draw_stages.job(&working.loading, layout, entry(route), route.1.blend())
        });
        let blur_jobs = (BlurStep::ALL.into_iter())
            .map(|step| blur_stages.job(&blur_pass, &blur_layout, step.fragment_entry(), None));
        let jobs: Vec<_> = draw_jobs.chain(blur_jobs).collect();
        let mut built = build_in_parallel(cache, &jobs)?.into_iter();
        let by_route: HashMap<_, _> = routes.into_iter().zip(built.by_ref()).collect();
        let draws = modes()
            .map(|(brushing, mode)| {
                let pipeline = &by_route[&(brushing, dual_source.route(mode))];
                ((brushing, mode), Arc::clone(pipeline))
            })
            .collect();
        let blurs = BlurStep::ALL.into_iter().zip(built).collect();
        Ok(Self {
            sets,
            working,
            blur_pass,
            dual_source,
            draws,
            blurs,
        })
    }

    pub(crate) fn draw(&self, brushing: Brushing, mode: BlendMode) -> &Arc<GraphicsPipeline> {
        &self.draws[&(brushing, mode)]
    }

    pub(crate) fn blur(&self, step: BlurStep) -> &Arc<GraphicsPipeline> {
        &self.blurs[&step]
    }
}
