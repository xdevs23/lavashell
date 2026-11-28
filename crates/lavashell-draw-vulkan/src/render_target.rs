// SPDX-License-Identifier: GPL-3.0-only
use crate::draw::SurfaceFrame;
use crate::error::VulkanDrawError;
use crate::frame_root::FrameRoot;
use crate::frame_slots::FrameSlots;
use crate::pipelines::WORKING_FORMAT;
use crate::surface_state::{SurfaceImages, SurfaceState, TargetImage};
use crate::{BACKEND_NAME, VulkanDrawBackend};
use lavashell_draw::{
    CanvasBackend, CompletedFrame, DrawError, ExecutionPlan, PixelExtent, ReadbackRequest,
};
use lavashell_store::SurfaceKey;
use lavashell_vulkan::{ImageFormat, RenderTarget};
use std::collections::hash_map::Entry;

impl CanvasBackend<RenderTarget> for VulkanDrawBackend {
    fn name(&self) -> &'static str {
        BACKEND_NAME
    }

    fn execute_plan(
        &mut self,
        target: &mut RenderTarget,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError> {
        let image = target.image();
        let format = image.format();
        if format != ImageFormat::Known(WORKING_FORMAT.format()) {
            return Err(VulkanDrawError::RenderTargetFormat { format }.into());
        }
        let extent = image.extent();
        plan.check_target_extent(PixelExtent::new(extent.width, extent.height)?)?;
        let resources = &mut self.resources;
        let surface = match self.surfaces.entry(target.key()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(missing) => missing.insert(SurfaceState {
                root: TargetImage::of(&resources.pipelines.working, image)?,
                images: SurfaceImages::new(&resources.device, extent)?,
                slots: FrameSlots::default(),
                host: None,
            }),
        };
        let mut frame = SurfaceFrame {
            root: &surface.root,
            images: &mut surface.images,
            slots: &mut surface.slots,
            target,
        };
        resources.draw(plan, &mut frame, FrameRoot::Render { request: readback })
    }

    fn retire(&mut self, surface: SurfaceKey) {
        self.retire_surface(surface);
    }
}
