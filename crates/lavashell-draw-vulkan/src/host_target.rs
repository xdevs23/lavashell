// SPDX-License-Identifier: GPL-3.0-only
use crate::draw::{DrawnFrame, SurfaceFrame};
use crate::frame_root::FrameRoot;
use crate::surface_state::SurfaceState;
use crate::{BACKEND_NAME, VulkanDrawBackend};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, CompletedFrame, DrawError, ExecutionPlan, HostTarget, ReadbackRequest,
    UntimedPasses, WorkingImage,
};
use lavashell_ids::SurfaceKey;
use std::collections::hash_map::Entry;

pub(crate) struct HostSurface {
    state: SurfaceState,
    decoded: WorkingImage,
}

impl CanvasBackend<HostTarget> for VulkanDrawBackend {
    fn name(&self) -> &'static str {
        BACKEND_NAME
    }

    fn pass_timing(&self) -> Result<(), UntimedPasses> {
        self.resources.pass_timing()
    }

    fn execute_plan(
        &mut self,
        target: &mut HostTarget,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError> {
        (self.draw_on_host(target, plan, readback)).map(|drawn| drawn.completed)
    }

    fn retire(&mut self, surface: &SurfaceKey) {
        self.retire_surface(surface);
    }
}

impl VulkanDrawBackend {
    pub(crate) fn draw_on_host(
        &mut self,
        target: &mut HostTarget,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<DrawnFrame, DrawError> {
        let extent = target.extent();
        plan.check_target_extent(extent)?;
        let resources = &mut self.resources;
        let surface = match self.hosts.entry(target.key().clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(missing) => {
                let size = vk::Extent2D {
                    width: extent.width(),
                    height: extent.height(),
                };
                missing.insert(HostSurface {
                    state: SurfaceState::new(&resources.device, &resources.pipelines, size)?,
                    decoded: WorkingImage::transparent(extent),
                })
            }
        };
        let HostSurface { state, decoded } = surface;
        let mut frame = SurfaceFrame {
            root: &state.root,
            images: &mut state.images,
            slots: &mut state.slots,
            space: &mut state.space,
        };
        let root = FrameRoot::Host {
            target,
            decoded,
            request: readback,
            working_read: None,
        };
        resources.draw(plan, &mut frame, root)
    }
}
