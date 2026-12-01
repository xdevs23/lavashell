// SPDX-License-Identifier: GPL-3.0-only
use crate::render_pass::RenderAreaGranularity;
use crate::{
    DebugMessenger, Device, DeviceRequest, Error, Features, Instance, InstanceRequest,
    PhysicalDevice,
};
use ash::vk;
use std::num::TryFromIntError;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum TestDeviceError {
    #[error(transparent)]
    Vulkan(#[from] Error),
    #[error("the Vulkan loader offers no physical device")]
    NoDevice,
    #[error(
        "the Vulkan loader offers several physical devices, {names:?}, where a test runs on one"
    )]
    SeveralDevices { names: Vec<String> },
    #[error("the test device offers no graphics queue")]
    NoGraphicsQueue,
    #[error("the graphics queue family index is outside the integer range Vulkan uses")]
    QueueFamily(#[from] TryFromIntError),
}

pub fn sole_graphics_device(
    instance: &Arc<Instance>,
) -> Result<(PhysicalDevice<'_>, u32), TestDeviceError> {
    let mut offered = instance.physical_devices()?;
    let physical = match offered.len() {
        0 => return Err(TestDeviceError::NoDevice),
        1 => offered.remove(0),
        _ => {
            let names = (offered.iter().map(PhysicalDevice::name)).collect::<Result<_, _>>()?;
            return Err(TestDeviceError::SeveralDevices { names });
        }
    };
    let family = (physical.queue_families().iter())
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or(TestDeviceError::NoGraphicsQueue)?;
    Ok((physical, u32::try_from(family)?))
}

pub fn open_test_device(
    features: Features,
) -> Result<(Arc<Device>, DebugMessenger), TestDeviceError> {
    open_test_device_through(features, Device::create)
}

pub fn open_test_device_with_forced_render_area_granularity(
    features: Features,
    forced: RenderAreaGranularity,
) -> Result<(Arc<Device>, DebugMessenger), TestDeviceError> {
    open_test_device_through(features, |physical, request| {
        Device::create_with_forced_render_area_granularity(physical, request, forced)
    })
}

fn open_test_device_through(
    features: Features,
    create: impl FnOnce(PhysicalDevice<'_>, &DeviceRequest) -> Result<Arc<Device>, Error>,
) -> Result<(Arc<Device>, DebugMessenger), TestDeviceError> {
    let instance = Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[ash::ext::debug_utils::NAME],
    })?;
    let messenger = DebugMessenger::new(&instance)?;
    let (physical, queue_family) = sole_graphics_device(&instance)?;
    let device = create(
        physical,
        &DeviceRequest {
            queue_family,
            extensions: &[
                ash::khr::external_memory_fd::NAME,
                ash::khr::external_semaphore_fd::NAME,
            ],
            features,
        },
    )?;
    Ok((device, messenger))
}
