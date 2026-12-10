// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_texture_sets::FrameTextureSets;
use crate::sampled_state::SAMPLED;
use crate::surface_state::TargetImage;
use ash::vk;
use lavashell_draw_gpu::CopyOutside;
use lavashell_draw_shaders::COVER_TRIANGLE_VERTICES;
use lavashell_vulkan::{GraphicsPipeline, Recording};
use std::sync::Arc;

pub(crate) struct CopyPass<'pass> {
    pub(crate) pipeline: &'pass Arc<GraphicsPipeline>,
    pub(crate) sets: &'pass mut FrameTextureSets,
}

fn fits_in(area: vk::Rect2D, extent: vk::Extent2D) -> bool {
    let reaches = |start: i32, length: u32, room: u32| {
        (u32::try_from(start).ok())
            .and_then(|start| start.checked_add(length))
            .is_some_and(|end| end <= room)
    };
    reaches(area.offset.x, area.extent.width, extent.width)
        && reaches(area.offset.y, area.extent.height, extent.height)
}

impl CopyPass<'_> {
    pub(crate) fn record(
        &mut self,
        recording: &mut Recording,
        source: &TargetImage,
        destination: &TargetImage,
        area: vk::Rect2D,
        outside: CopyOutside,
    ) -> Result<(), VulkanDrawError> {
        let source_extent = source.image().extent();
        if !fits_in(area, source_extent) {
            return Err(VulkanDrawError::CopyOutsideSource {
                area,
                source_extent,
            });
        }
        let recorded = VulkanDrawError::at(BackendStep::RecordFrame);
        (recording.transition(source.image(), SAMPLED)).map_err(&recorded)?;
        let set = self.sets.single_image(source.view())?;
        let loading = destination.loading();
        let aligned = loading.aligned_area(area).map_err(&recorded)?;
        let target = if outside == CopyOutside::Discard || aligned == area {
            destination.discarding()
        } else {
            loading
        };
        (recording.record_render_pass_over(target, aligned, |pass| {
            pass.set_scissor(area)?;
            pass.bind_pipeline(self.pipeline)?;
            pass.bind_descriptor_sets(&[&set])?;
            pass.draw(COVER_TRIANGLE_VERTICES, 1, 0)
        }))
        .map_err(recorded)
    }
}

#[cfg(test)]
mod tests;
