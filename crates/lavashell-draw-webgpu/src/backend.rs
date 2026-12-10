// SPDX-License-Identifier: GPL-3.0-only
use crate::draw::{DrawResources, FrameFailure};
use crate::error::WebGpuDrawError;
use crate::output_encode::surface_encoding;
use crate::pipelines::WebGpuPipelines;
use crate::render_target::{WebGpuRenderTarget, target_extent};
use crate::surface_state::SurfaceState;
use lavashell_draw::{
    CanvasBackend, CompletedFrame, DrawError, ExecutionPlan, OutputColorSpace, SurfaceBackend,
    SurfaceHistory, UntimedPasses,
};
use lavashell_ids::SurfaceKey;
use lavashell_webgpu::{CanvasFormat, WebGpuDevice};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

pub struct WebGpuDrawBackend {
    resources: DrawResources,
    surfaces: HashMap<SurfaceKey, SurfaceState>,
}

impl WebGpuDrawBackend {
    pub fn new(pipelines: Arc<WebGpuPipelines>) -> Result<Self, WebGpuDrawError> {
        Ok(Self {
            resources: DrawResources::new(pipelines)?,
            surfaces: HashMap::new(),
        })
    }
}

fn surface_of<'surfaces>(
    surfaces: &'surfaces mut HashMap<SurfaceKey, SurfaceState>,
    device: &Arc<WebGpuDevice>,
    target: &WebGpuRenderTarget,
) -> Result<&'surfaces mut SurfaceState, WebGpuDrawError> {
    let size = target.texture().size();
    Ok(match surfaces.entry(target.key().clone()) {
        Entry::Occupied(known) => {
            let known = known.into_mut();
            if known.size() != size {
                *known = SurfaceState::new(device, size)?;
            }
            known
        }
        Entry::Vacant(missing) => missing.insert(SurfaceState::new(device, size)?),
    })
}

impl CanvasBackend<WebGpuRenderTarget> for WebGpuDrawBackend {
    fn pass_timing(&self) -> Result<(), UntimedPasses> {
        self.resources.pass_timing()
    }

    fn execute_plan(
        &mut self,
        target: &mut WebGpuRenderTarget,
        plan: &ExecutionPlan,
    ) -> Result<CompletedFrame, DrawError> {
        self.resources.require_device()?;
        plan.check_target_extent(target_extent(target)?)?;
        let surface = surface_of(&mut self.surfaces, self.resources.device(), target)?;
        match self.resources.draw(plan, target, surface) {
            Ok(frame) => Ok(frame),
            Err(FrameFailure::Preparing(failure)) => Err(failure),
            Err(FrameFailure::Committing(failure)) => {
                self.retire(target.key());
                Err(failure.into())
            }
        }
    }

    fn retire(&mut self, surface: &SurfaceKey) {
        self.surfaces.retain(|key, _| key != surface);
    }
}

impl SurfaceBackend<WebGpuRenderTarget, CanvasFormat> for WebGpuDrawBackend {
    fn surface_encoding(&self, format: CanvasFormat) -> Option<OutputColorSpace> {
        surface_encoding(format)
    }

    fn surface_history(&self, surface: &SurfaceKey) -> SurfaceHistory {
        if self.surfaces.contains_key(surface) {
            SurfaceHistory::Preserved
        } else {
            SurfaceHistory::Empty
        }
    }
}
