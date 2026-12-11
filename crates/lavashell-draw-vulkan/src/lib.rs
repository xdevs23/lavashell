// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod register;

mod blank_texture;
mod blend_state;
mod draw;
mod error;
mod external_layouts;
mod external_sampling;
mod frame_path;
mod frame_root;
mod frame_slots;
mod frame_texture_sets;
mod generation_releases;
mod glyph_atlas_host;
mod glyph_pages;
mod instance_buffer;
mod level_generation;
mod output_encode;
mod pipeline_compiler;
mod pipelines;
mod program_modules;
mod recorder;
mod render_target;
mod resources;
mod sampled_state;
mod shader_calibration;
mod shader_routing;
mod spirv_programs;
mod staged_uploads;
mod steps;
mod surface_state;
mod target_copy;
#[cfg(test)]
mod test_device;
mod texture_slots;
mod uploaded_images;

pub use error::{BackendStep, VulkanDrawError};

use draw::DrawResources;
use lavashell_draw::ProgramLayer;
use lavashell_draw_shaders::Partition;
use lavashell_ids::SurfaceKey;
use lavashell_vulkan::{PipelineCache, ShaderProbes};
use pipelines::Pipelines;
use render_target::RenderSurface;
use shader_routing::{CalibrationStore, ShaderRouting};
use std::collections::HashMap;
use std::sync::Arc;

pub const BACKEND_NAME: &str = "vulkan";

pub struct VulkanDrawBackend {
    resources: DrawResources,
    renders: HashMap<SurfaceKey, RenderSurface>,
}

impl VulkanDrawBackend {
    pub fn new(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
    ) -> Result<Self, VulkanDrawError> {
        let routing = ShaderRouting::asynchronous(Arc::new(Partition::specialized()));
        Self::routed(Pipelines::new(cache, programs)?, routing)
    }

    pub(crate) fn calibrating_shader_groups(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
        store: CalibrationStore,
        stored: Option<&[u8]>,
        probes: ShaderProbes,
    ) -> Result<Self, VulkanDrawError> {
        let routing = ShaderRouting::calibrating(store, stored, probes);
        Self::routed(Pipelines::new(cache, programs)?, routing)
    }

    pub(crate) fn probing(pipelines: Pipelines) -> Result<Self, VulkanDrawError> {
        Self::routed(
            pipelines,
            ShaderRouting::fixed(Arc::new(Partition::specialized())),
        )
    }

    fn routed(pipelines: Pipelines, routing: ShaderRouting) -> Result<Self, VulkanDrawError> {
        Ok(Self {
            resources: DrawResources::new(pipelines, routing)?,
            renders: HashMap::new(),
        })
    }

    pub(crate) fn route_by(&mut self, partition: Arc<Partition>) {
        self.resources.routing.route_by(partition);
    }

    pub(crate) const fn pipelines(&self) -> &Pipelines {
        &self.resources.pipelines
    }

    pub(crate) const fn pipelines_mut(&mut self) -> &mut Pipelines {
        &mut self.resources.pipelines
    }

    fn retire_surface(&mut self, surface: &SurfaceKey) {
        let _released_with_its_output: Option<RenderSurface> = self.renders.remove(surface);
    }
}
