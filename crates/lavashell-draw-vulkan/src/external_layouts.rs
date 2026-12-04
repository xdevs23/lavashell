// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::error::{BackendStep, VulkanDrawError};
use crate::pipelines::{DESTINATION_BINDING, MASK_BINDING};
use crate::programs::ExternalBrushing;
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    DescriptorBinding, DescriptorKind, DescriptorSetLayout, Device, ExternalSampler,
    ExternalSampling, ImageSamplerPair, PipelineLayout, PushConstantRange, ResourceSlot,
    ShaderStage, ShaderStages,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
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
    pub(crate) device: &'build Arc<Device>,
    pub(crate) frame: &'build Arc<DescriptorSetLayout>,
    pub(crate) constants: &'build [PushConstantRange],
}

struct SampledThrough {
    set_layout: Arc<DescriptorSetLayout>,
    layout: Arc<PipelineLayout>,
}

#[derive(Default)]
pub(crate) struct ExternalLayouts {
    sets: HashMap<ExternalSet, SampledThrough>,
}

impl SampledThrough {
    fn new(build: &ExternalBuild<'_>, set: ExternalSet) -> Result<Self, VulkanDrawError> {
        let create = VulkanDrawError::at(BackendStep::CreatePipelines);
        let fragment = ShaderStages::new([ShaderStage::Fragment]);
        let sampled_images: Vec<_> = (set.sampled_bindings())
            .map(|binding| DescriptorBinding {
                binding,
                kind: DescriptorKind::SampledImage,
                stages: fragment,
            })
            .collect();
        let sampler = ExternalSampler::new(build.device, set.sampling).map_err(&create)?;
        let set_layout = (sampler.set_layout(&sampled_images, EXTERNAL_BINDING, fragment))
            .map_err(|error| create(error.into()))?;
        let layout = PipelineLayout::new(
            build.device,
            vec![Arc::clone(build.frame), Arc::clone(&set_layout)],
            build.constants.to_vec(),
        )
        .map_err(&create)?;
        Ok(Self { set_layout, layout })
    }
}

impl ExternalLayouts {
    pub(crate) fn pipeline_layout(
        &mut self,
        build: &ExternalBuild<'_>,
        set: ExternalSet,
    ) -> Result<&Arc<PipelineLayout>, VulkanDrawError> {
        let sampled = match self.sets.entry(set) {
            Entry::Occupied(created) => created.into_mut(),
            Entry::Vacant(missing) => missing.insert(SampledThrough::new(build, set)?),
        };
        Ok(&sampled.layout)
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
