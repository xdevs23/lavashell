// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod register;

mod blend_route;
mod draw;
mod error;
mod frame_root;
mod frame_slots;
mod host_target;
#[cfg(test)]
mod lavapipe;
mod packing;
mod pipeline_jobs;
mod pipelines;
mod prelude;
mod programs;
mod recorder;
mod records;
mod render_target;
mod resources;
mod shader_codes;
mod steps;
mod surface_state;
mod texture_sets;

pub use error::{BackendStep, CountedValue, VulkanDrawError};
pub use programs::ShaderProgram;

use draw::DrawResources;
use lavashell_store::SurfaceKey;
use lavashell_vulkan::PipelineCache;
use std::collections::HashMap;
use surface_state::SurfaceState;

pub const BACKEND_NAME: &str = "vulkan";

pub struct VulkanDrawBackend {
    resources: DrawResources,
    surfaces: HashMap<SurfaceKey, SurfaceState>,
}

impl VulkanDrawBackend {
    pub fn new(cache: &PipelineCache) -> Result<Self, VulkanDrawError> {
        Ok(Self {
            resources: DrawResources::new(cache)?,
            surfaces: HashMap::new(),
        })
    }

    fn retire_surface(&mut self, surface: SurfaceKey) {
        let _released_with_its_images: Option<SurfaceState> = self.surfaces.remove(&surface);
    }
}
