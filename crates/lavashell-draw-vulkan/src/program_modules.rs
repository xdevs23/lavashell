// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::programs::Program;
use lavashell_vulkan::{
    Blend, GraphicsPipeline, GraphicsPipelineSpec, ImageSamplerPair, PipelineCache, PipelineLayout,
    RenderPass, ShaderModule, ShaderStage,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) enum FragmentWords {
    Separate,
    Combining(ImageSamplerPair),
}

#[derive(Clone, Copy)]
pub(crate) struct PipelineShape<'shape> {
    pub(crate) pass: &'shape Arc<RenderPass>,
    pub(crate) layout: &'shape Arc<PipelineLayout>,
    pub(crate) entry: &'static str,
    pub(crate) blend: Option<Blend>,
}

pub(crate) struct ProgramModules {
    program: Program,
    fragment_words: FragmentWords,
    vertex: ShaderModule,
    fragments: HashMap<&'static str, ShaderModule>,
}

impl ProgramModules {
    pub(crate) fn new(
        cache: &PipelineCache,
        program: Program,
        fragment_words: FragmentWords,
    ) -> Result<Self, VulkanDrawError> {
        let vertex = program.stage(cache.device(), ShaderStage::Vertex, program.vertex_entry())?;
        Ok(Self {
            program,
            fragment_words,
            vertex,
            fragments: HashMap::new(),
        })
    }

    pub(crate) fn build(
        &mut self,
        cache: &PipelineCache,
        shape: PipelineShape<'_>,
    ) -> Result<Arc<GraphicsPipeline>, VulkanDrawError> {
        let fragment = match self.fragments.entry(shape.entry) {
            Entry::Occupied(compiled) => compiled.into_mut(),
            Entry::Vacant(missing) => {
                let device = cache.device();
                missing.insert(match self.fragment_words {
                    FragmentWords::Separate => {
                        (self.program).stage(device, ShaderStage::Fragment, shape.entry)?
                    }
                    FragmentWords::Combining(pair) => {
                        (self.program).fragment_combining(device, shape.entry, pair)?
                    }
                })
            }
        };
        let spec = GraphicsPipelineSpec {
            cache,
            vertex: &self.vertex,
            fragment,
            blend: shape.blend,
        };
        GraphicsPipeline::new(shape.pass, shape.layout, spec)
            .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
    }
}
