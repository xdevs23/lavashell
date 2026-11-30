// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use ash::vk;
use lavashell_draw::{FramesInFlight, GlyphAtlasHost};
use lavashell_vulkan::{Device, HeapBudget, MemoryBudgetSupport};

pub(crate) struct DeviceAtlasHost {
    largest_image_side: u32,
    budget: Option<MemoryBudgetSupport>,
    frames_in_flight: FramesInFlight,
    spare_memory_bytes: Option<u64>,
}

fn device_local(heap: &vk::MemoryHeap) -> bool {
    heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL)
}

fn spare_device_local_bytes(heaps: &[HeapBudget]) -> u64 {
    (heaps.iter())
        .filter(|heap| device_local(&heap.heap))
        .map(|heap| heap.budget.saturating_sub(heap.usage))
        .sum()
}

impl DeviceAtlasHost {
    pub(crate) fn of(device: &Device) -> Result<Self, VulkanDrawError> {
        let physical = device.physical_device();
        let budget = (physical.memory_budget_support())
            .map_err(VulkanDrawError::at(BackendStep::ReadMemoryBudget))?;
        let mut host = Self {
            largest_image_side: physical.properties().limits.max_image_dimension2_d,
            budget,
            frames_in_flight: FramesInFlight::default(),
            spare_memory_bytes: None,
        };
        host.start_frame(device, FramesInFlight::default())?;
        Ok(host)
    }

    pub(crate) fn start_frame(
        &mut self,
        device: &Device,
        progress: FramesInFlight,
    ) -> Result<(), VulkanDrawError> {
        let physical = device.physical_device();
        let heaps = (self.budget.as_ref())
            .map(|support| physical.memory_budget_with(support))
            .transpose()
            .map_err(VulkanDrawError::at(BackendStep::ReadMemoryBudget))?;
        self.frames_in_flight = progress;
        self.spare_memory_bytes = heaps.as_deref().map(spare_device_local_bytes);
        Ok(())
    }
}

impl GlyphAtlasHost for DeviceAtlasHost {
    fn largest_image_side(&self) -> u32 {
        self.largest_image_side
    }

    fn frames_in_flight(&self) -> FramesInFlight {
        self.frames_in_flight
    }

    fn spare_memory_bytes(&self) -> Option<u64> {
        self.spare_memory_bytes
    }
}

#[cfg(test)]
mod tests;
