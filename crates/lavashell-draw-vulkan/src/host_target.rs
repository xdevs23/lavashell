// SPDX-License-Identifier: GPL-3.0-only
use crate::draw::{DrawResources, SurfaceFrame};
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_root::FrameRoot;
use crate::frame_slots::FrameSlots;
use crate::surface_state::{HostRoot, SurfaceImages, SurfaceState, TargetImage};
use crate::{BACKEND_NAME, VulkanDrawBackend};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, CompletedFrame, DrawError, ExecutionPlan, HostTarget, PixelExtent,
    ReadbackRequest, WorkingImage,
};
use lavashell_store::SurfaceKey;
use lavashell_vulkan::{Commands, Recorded};
use std::collections::hash_map::Entry;

const RESTING: vk::ImageLayout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;

fn host_root(
    resources: &DrawResources,
    root: &TargetImage,
    extent: PixelExtent,
) -> Result<HostRoot, VulkanDrawError> {
    let create = VulkanDrawError::at(BackendStep::CreateSurfaceImages);
    let mut recording =
        (Commands::new(&resources.device).and_then(Commands::record)).map_err(&create)?;
    recording.discard(root.image(), RESTING).map_err(&create)?;
    let (created, target) = (recording.finish())
        .and_then(|recorded: Recorded| recorded.submit_as_render_target(root.image(), RESTING))
        .map_err(&create)?;
    let _idle_after_the_first_layout: Commands = created
        .reclaim()
        .map_err(VulkanDrawError::at(BackendStep::WaitForFrame))?;
    Ok(HostRoot {
        target,
        decoded: WorkingImage::transparent(extent),
    })
}

impl CanvasBackend<HostTarget> for VulkanDrawBackend {
    fn name(&self) -> &'static str {
        BACKEND_NAME
    }

    fn execute_plan(
        &mut self,
        target: &mut HostTarget,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError> {
        let extent = target.extent();
        plan.check_target_extent(extent)?;
        let resources = &mut self.resources;
        let surface = match self.surfaces.entry(target.key()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(missing) => {
                let size = vk::Extent2D {
                    width: extent.width(),
                    height: extent.height(),
                };
                let root =
                    TargetImage::working(&resources.device, &resources.pipelines.working, size)?;
                missing.insert(SurfaceState {
                    images: SurfaceImages::new(&resources.device, size)?,
                    root,
                    slots: FrameSlots::default(),
                    host: None,
                })
            }
        };
        let SurfaceState {
            root,
            images,
            slots,
            host,
        } = surface;
        let host = match host {
            Some(host) => host,
            None => host.insert(host_root(resources, root, extent)?),
        };
        let mut frame = SurfaceFrame {
            root,
            images,
            slots,
            target: &mut host.target,
        };
        let root = FrameRoot::Host {
            target,
            decoded: &mut host.decoded,
            request: readback,
        };
        resources.draw(plan, &mut frame, root)
    }

    fn retire(&mut self, surface: SurfaceKey) {
        self.retire_surface(surface);
    }
}
