// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanDrawError;
use crate::pipelines::WORKING_FORMAT;
use ash::vk;
use lavashell_draw::DrawError;
use lavashell_vulkan::{
    Commands, Device, DeviceRequest, Features, Image, ImageDescription, Instance, InstanceRequest,
    RenderTarget,
};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub(crate) enum LavapipeTestFailure {
    #[error(transparent)]
    Vulkan(#[from] lavashell_vulkan::Error),
    #[error(transparent)]
    Backend(#[from] VulkanDrawError),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the lavapipe device offers no graphics queue")]
    NoGraphicsQueue,
    #[error("the graphics queue family index is outside the integer range Vulkan uses")]
    QueueFamily(#[from] std::num::TryFromIntError),
}

pub(crate) fn open_lavapipe_device() -> Result<Arc<Device>, LavapipeTestFailure> {
    let instance = Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[],
    })?;
    let physical = instance.physical_device_with_driver(vk::DriverId::MESA_LLVMPIPE)?;
    let family = (physical.queue_families().iter())
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or(LavapipeTestFailure::NoGraphicsQueue)?;
    Ok(Device::create(
        physical,
        &DeviceRequest {
            queue_family: u32::try_from(family)?,
            extensions: &[],
            features: Features::default(),
        },
    )?)
}

pub(crate) fn create_render_target(
    device: &Arc<Device>,
    extent: vk::Extent2D,
) -> Result<RenderTarget, LavapipeTestFailure> {
    let image = Image::new(
        device,
        &ImageDescription {
            format: WORKING_FORMAT.format(),
            extent,
            usage: vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
        },
    )?;
    let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&image, resting)?;
    let (created, target) = (recording.finish()?).submit_as_render_target(&image, resting)?;
    let _idle_commands: Commands = created.reclaim()?;
    Ok(target)
}
