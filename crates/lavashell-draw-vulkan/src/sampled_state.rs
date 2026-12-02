// SPDX-License-Identifier: GPL-3.0-only
use ash::vk;
use lavashell_vulkan::{ImageState, QueueFamily};

pub(crate) const SAMPLED: ImageState = ImageState::new(
    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
    QueueFamily::Device,
);
