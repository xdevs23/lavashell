// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::pipelines::LAYER_BINDING;
use crate::sampled_state::SAMPLED;
use crate::surface_state::TargetImage;
use ash::vk;
use lavashell_vulkan::{DescriptorPool, DescriptorSet, GraphicsPipeline, Recording, SampledLayout};
use std::sync::Arc;

pub(crate) struct CopyPass<'pass> {
    pub(crate) pipeline: &'pass Arc<GraphicsPipeline>,
    pub(crate) sets: &'pass Arc<DescriptorPool>,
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
        &self,
        recording: &mut Recording,
        source: &TargetImage,
        destination: &TargetImage,
        area: vk::Rect2D,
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
        let set =
            (self.source_set(source)).map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
        let loading = destination.loading();
        let aligned = loading.aligned_area(area).map_err(&recorded)?;
        (recording.record_render_pass_over(loading, aligned, |pass| {
            pass.set_scissor(area)?;
            pass.bind_pipeline(self.pipeline)?;
            pass.bind_descriptor_sets(&[&set])?;
            pass.draw(3, 1, 0)
        }))
        .map_err(recorded)
    }

    fn source_set(
        &self,
        source: &TargetImage,
    ) -> Result<Arc<DescriptorSet>, lavashell_vulkan::Error> {
        let mut set = self.sets.allocate()?;
        set.write_sampled_image(LAYER_BINDING, source.view(), SampledLayout::ShaderReadOnly)?;
        Ok(Arc::new(set))
    }
}

#[cfg(test)]
mod tests;
