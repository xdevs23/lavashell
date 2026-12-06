// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::error::{BackendStep, VulkanDrawError};
use crate::programs::ExternalBrushing;
use crate::texture_slots::TextureSlot;
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    DescriptorSetLayout, Device, ExternalSampler, ExternalSampling, ImageSamplerPair,
    PipelineLayout, PushConstantRange, ResourceSlot, ShaderStage, ShaderStages,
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
    sets: HashMap<ExternalSampling, SampledThrough>,
}

impl SampledThrough {
    fn new(build: &ExternalBuild<'_>, sampling: ExternalSampling) -> Result<Self, VulkanDrawError> {
        let create = VulkanDrawError::at(BackendStep::CreatePipelines);
        let fragment = ShaderStages::new([ShaderStage::Fragment]);
        let sampler = ExternalSampler::new(build.device, sampling).map_err(&create)?;
        let sampled_images = TextureSlot::layout_bindings();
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
        sampling: ExternalSampling,
    ) -> Result<&Arc<PipelineLayout>, VulkanDrawError> {
        let sampled = match self.sets.entry(sampling) {
            Entry::Occupied(created) => created.into_mut(),
            Entry::Vacant(missing) => missing.insert(SampledThrough::new(build, sampling)?),
        };
        Ok(&sampled.layout)
    }

    pub(crate) fn set_layout(
        &self,
        sampling: ExternalSampling,
    ) -> Result<&Arc<DescriptorSetLayout>, VulkanDrawError> {
        (self.sets.get(&sampling))
            .map(|sampled| &sampled.set_layout)
            .ok_or(VulkanDrawError::ExternalSamplingNotPrepared { sampling })
    }
}
