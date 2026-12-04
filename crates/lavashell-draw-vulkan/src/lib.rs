// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod register;

mod blend_route;
mod draw;
mod error;
mod external_layouts;
mod frame_root;
mod frame_slots;
mod frame_texture_sets;
mod generation_releases;
mod glyph_atlas_host;
mod glyph_pages;
mod held_images;
mod host_target;
mod instance_space;
mod level_generation;
mod output_encode;
mod packing;
mod pipelines;
mod prelude;
mod program_modules;
mod programs;
mod recorder;
mod records;
mod render_target;
mod resources;
mod sampled_state;
mod shader_calibration;
mod shader_codes;
mod shader_composer;
mod shader_groups;
mod shader_routing;
mod staged_uploads;
mod steps;
mod surface_state;
mod target_copy;
#[cfg(test)]
mod test_device;
mod texture_sets;
mod uploaded_images;
mod workload;

pub use error::{BackendStep, CountedValue, VulkanDrawError};
pub use programs::ShaderProgram;
pub use shader_groups::ShaderGroup;

use draw::DrawResources;
use frame_slots::FRAMES_IN_FLIGHT;
use host_target::HostSurface;
use lavashell_draw::ProgramLayer;
use lavashell_ids::SurfaceKey;
use lavashell_vulkan::PipelineCache;
use pipelines::Pipelines;
use render_target::RenderSurface;
use shader_groups::Partition;
use shader_routing::{CalibrationStore, ShaderRouting};
use std::collections::HashMap;
use std::sync::Arc;

pub const BACKEND_NAME: &str = "vulkan";

pub struct VulkanDrawBackend {
    resources: DrawResources,
    hosts: HashMap<SurfaceKey, HostSurface>,
    renders: HashMap<SurfaceKey, RenderSurface>,
}

impl VulkanDrawBackend {
    pub fn new(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
    ) -> Result<Self, VulkanDrawError> {
        let routing = ShaderRouting::fixed(Arc::new(Partition::full()));
        Ok(Self::routed(Pipelines::new(cache, programs)?, routing))
    }

    pub(crate) fn calibrating_shader_groups(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
        store: CalibrationStore,
        stored: Option<&[u8]>,
    ) -> Result<Self, VulkanDrawError> {
        let routing = ShaderRouting::calibrating(store, stored);
        Ok(Self::routed(Pipelines::new(cache, programs)?, routing))
    }

    pub(crate) fn probing(pipelines: Pipelines) -> Self {
        Self::routed(pipelines, ShaderRouting::fixed(Arc::new(Partition::full())))
    }

    fn routed(pipelines: Pipelines, routing: ShaderRouting) -> Self {
        Self {
            resources: DrawResources::new(pipelines, routing),
            hosts: HashMap::new(),
            renders: HashMap::new(),
        }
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

    #[must_use]
    pub const fn frames_in_flight(&self) -> usize {
        FRAMES_IN_FLIGHT
    }

    fn retire_surface(&mut self, surface: &SurfaceKey) {
        let _released_with_its_images: Option<HostSurface> = self.hosts.remove(surface);
        let _released_with_its_output: Option<RenderSurface> = self.renders.remove(surface);
    }
}
