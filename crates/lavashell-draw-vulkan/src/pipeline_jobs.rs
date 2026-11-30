// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use lavashell_vulkan::{
    Blend, GraphicsPipeline, GraphicsPipelineSpec, PipelineCache, PipelineLayout, RenderPass,
    ShaderModule,
};
use std::num::NonZeroUsize;
use std::sync::Arc;

pub(crate) struct PipelineJob<'stages> {
    pub(crate) pass: &'stages Arc<RenderPass>,
    pub(crate) layout: &'stages Arc<PipelineLayout>,
    pub(crate) vertex: &'stages ShaderModule,
    pub(crate) fragment: &'stages ShaderModule,
    pub(crate) blend: Option<Blend>,
}

impl PipelineJob<'_> {
    pub(crate) fn build(
        &self,
        cache: &PipelineCache,
    ) -> Result<Arc<GraphicsPipeline>, VulkanDrawError> {
        let spec = GraphicsPipelineSpec {
            cache,
            vertex: self.vertex,
            fragment: self.fragment,
            blend: self.blend,
        };
        GraphicsPipeline::new(self.pass, self.layout, spec)
            .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
    }
}

pub(crate) fn build_in_parallel(
    cache: &PipelineCache,
    jobs: &[PipelineJob<'_>],
) -> Result<Vec<Arc<GraphicsPipeline>>, VulkanDrawError> {
    let workers = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let jobs_per_worker = jobs.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        let running: Vec<_> = (jobs.chunks(jobs_per_worker))
            .map(|chunk| {
                scope.spawn(move || {
                    (chunk.iter())
                        .map(|job| job.build(cache))
                        .collect::<Result<Vec<_>, _>>()
                })
            })
            .collect();
        let mut built = Vec::with_capacity(jobs.len());
        for worker in running {
            built.extend(
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?,
            );
        }
        Ok(built)
    })
}
