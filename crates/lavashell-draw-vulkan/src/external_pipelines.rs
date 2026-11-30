// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::error::{BackendStep, VulkanDrawError};
use crate::pipeline_jobs::{PipelineJob, build_in_parallel};
use crate::pipelines::{DESTINATION_BINDING, MASK_BINDING};
use crate::programs::{ExternalBrushing, Program};
use lavashell_vulkan::{
    DescriptorBinding, DescriptorKind, DescriptorSetLayout, ExternalSampler, ExternalSampling,
    GraphicsPipeline, ImageSamplerPair, PipelineCache, PipelineLayout, PushConstantRange,
    RenderPass, ResourceSlot, ShaderModule, ShaderStage, ShaderStages,
};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(crate) const EXTERNAL_BINDING: u32 = 4;
const EXTERNAL_SAMPLER_BINDING: u32 = 5;
const EXTERNAL_SET: u32 = 1;
pub(crate) const EXTERNAL_PAIR: ImageSamplerPair = ImageSamplerPair {
    image: ResourceSlot {
        set: EXTERNAL_SET,
        binding: EXTERNAL_BINDING,
    },
    sampler: ResourceSlot {
        set: EXTERNAL_SET,
        binding: EXTERNAL_SAMPLER_BINDING,
    },
};

pub(crate) type ExternalRoute = (ExternalBrushing, ExternalSampling, BlendRoute);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ExternalSet {
    brushing: ExternalBrushing,
    pub(crate) sampling: ExternalSampling,
    reads_destination: bool,
}

impl ExternalSet {
    pub(crate) const fn of((brushing, sampling, route): ExternalRoute) -> Self {
        Self {
            brushing,
            sampling,
            reads_destination: route.reads_destination(),
        }
    }

    fn sampled_bindings(self) -> impl Iterator<Item = u32> {
        let mask = matches!(self.brushing, ExternalBrushing::GlyphImage).then_some(MASK_BINDING);
        let destination = self.reads_destination.then_some(DESTINATION_BINDING);
        mask.into_iter().chain(destination)
    }
}

pub(crate) struct ExternalBuild<'build> {
    pub(crate) cache: &'build PipelineCache,
    pub(crate) frame: &'build Arc<DescriptorSetLayout>,
    pub(crate) pass: &'build Arc<RenderPass>,
    pub(crate) constants: &'build [PushConstantRange],
}

struct ExternalStages {
    program: Program,
    vertex: ShaderModule,
    fragments: HashMap<&'static str, ShaderModule>,
}

struct SampledThrough {
    set_layout: Arc<DescriptorSetLayout>,
    layout: Arc<PipelineLayout>,
}

#[derive(Default)]
pub(crate) struct ExternalPipelines {
    stages: Option<ExternalStages>,
    sets: HashMap<ExternalSet, SampledThrough>,
    pipelines: HashMap<ExternalRoute, Arc<GraphicsPipeline>>,
}

impl SampledThrough {
    fn new(build: &ExternalBuild<'_>, set: ExternalSet) -> Result<Self, VulkanDrawError> {
        let device = build.cache.device();
        let create = VulkanDrawError::at(BackendStep::CreatePipelines);
        let fragment = ShaderStages::new([ShaderStage::Fragment]);
        let sampled_images: Vec<_> = (set.sampled_bindings())
            .map(|binding| DescriptorBinding {
                binding,
                kind: DescriptorKind::SampledImage,
                stages: fragment,
            })
            .collect();
        let sampler = ExternalSampler::new(device, set.sampling).map_err(&create)?;
        let set_layout = (sampler.set_layout(&sampled_images, EXTERNAL_BINDING, fragment))
            .map_err(|error| create(error.into()))?;
        let layout = PipelineLayout::new(
            device,
            vec![Arc::clone(build.frame), Arc::clone(&set_layout)],
            build.constants.to_vec(),
        )
        .map_err(&create)?;
        Ok(Self { set_layout, layout })
    }
}

impl ExternalStages {
    fn new(build: &ExternalBuild<'_>) -> Result<Self, VulkanDrawError> {
        let program = Program::parse_external()?;
        let vertex = program.stage(
            build.cache.device(),
            ShaderStage::Vertex,
            program.vertex_entry(),
        )?;
        Ok(Self {
            program,
            vertex,
            fragments: HashMap::new(),
        })
    }

    fn compile(
        &mut self,
        build: &ExternalBuild<'_>,
        entry: &'static str,
    ) -> Result<(), VulkanDrawError> {
        if self.fragments.contains_key(entry) {
            return Ok(());
        }
        let module =
            (self.program).fragment_combining(build.cache.device(), entry, EXTERNAL_PAIR)?;
        let _first_module = self.fragments.insert(entry, module);
        Ok(())
    }
}

impl ExternalPipelines {
    pub(crate) fn prepare(
        &mut self,
        build: &ExternalBuild<'_>,
        routes: impl IntoIterator<Item = ExternalRoute>,
    ) -> Result<(), VulkanDrawError> {
        let mut seen = HashSet::new();
        let missing: Vec<_> = (routes.into_iter())
            .filter(|route| !self.pipelines.contains_key(route) && seen.insert(*route))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let stages = match &mut self.stages {
            Some(stages) => stages,
            None => self.stages.insert(ExternalStages::new(build)?),
        };
        for &(brushing, sampling, route) in &missing {
            stages.compile(build, brushing.fragment_entry(route))?;
            let set = ExternalSet::of((brushing, sampling, route));
            if let Entry::Vacant(missing_set) = self.sets.entry(set) {
                let _sampled = missing_set.insert(SampledThrough::new(build, set)?);
            }
        }
        let jobs: Vec<_> = (missing.iter())
            .map(|&(brushing, sampling, route)| PipelineJob {
                pass: build.pass,
                layout: &self.sets[&ExternalSet::of((brushing, sampling, route))].layout,
                vertex: &stages.vertex,
                fragment: &stages.fragments[brushing.fragment_entry(route)],
                blend: route.blend(),
            })
            .collect();
        let created = build_in_parallel(build.cache, &jobs)?;
        self.pipelines.extend(missing.into_iter().zip(created));
        Ok(())
    }

    pub(crate) fn pipeline(
        &self,
        route: ExternalRoute,
    ) -> Result<&Arc<GraphicsPipeline>, VulkanDrawError> {
        let (_brushing_not_reported, sampling, _blend_not_reported) = route;
        (self.pipelines.get(&route))
            .ok_or(VulkanDrawError::ExternalSamplingNotPrepared { sampling })
    }

    pub(crate) fn set_layout(
        &self,
        set: ExternalSet,
    ) -> Result<&Arc<DescriptorSetLayout>, VulkanDrawError> {
        (self.sets.get(&set))
            .map(|sampled| &sampled.set_layout)
            .ok_or(VulkanDrawError::ExternalSamplingNotPrepared {
                sampling: set.sampling,
            })
    }
}
