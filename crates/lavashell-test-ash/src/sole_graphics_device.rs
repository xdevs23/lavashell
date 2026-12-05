// SPDX-License-Identifier: GPL-3.0-only
use ash::vk;
use std::ffi::FromBytesUntilNulError;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub enum SoleDeviceError {
    #[error("the Vulkan loader cannot list the physical devices")]
    Enumerate(#[source] vk::Result),
    #[error("the Vulkan loader offers no physical device")]
    NoDevice,
    #[error(
        "the Vulkan loader offers several physical devices, {names:?}, where a test runs on one"
    )]
    SeveralDevices { names: Vec<String> },
    #[error("a physical device reports a name without a terminating null")]
    Name(#[source] FromBytesUntilNulError),
    #[error("the test device offers no graphics queue")]
    NoGraphicsQueue,
    #[error("the graphics queue family index is outside the integer range Vulkan uses")]
    QueueFamily(#[from] TryFromIntError),
}

/// # Safety
/// The instance is live.
pub unsafe fn sole_graphics_device(
    instance: &ash::Instance,
) -> Result<(vk::PhysicalDevice, u32), SoleDeviceError> {
    // SAFETY: ash 0.38 offers vkEnumeratePhysicalDevices only as an unsafe function. The caller guarantees that the
    // instance is live.
    let offered =
        unsafe { instance.enumerate_physical_devices() }.map_err(SoleDeviceError::Enumerate)?;
    let physical = match offered.as_slice() {
        [] => return Err(SoleDeviceError::NoDevice),
        [physical] => *physical,
        several => {
            let names = (several.iter())
                .map(|physical| {
                    // SAFETY: ash 0.38 offers vkGetPhysicalDeviceProperties only as an unsafe function. The handle
                    // was enumerated from the live instance just above.
                    let properties = unsafe { instance.get_physical_device_properties(*physical) };
                    let name = properties
                        .device_name_as_c_str()
                        .map_err(SoleDeviceError::Name)?;
                    Ok(name.to_string_lossy().into_owned())
                })
                .collect::<Result<_, SoleDeviceError>>()?;
            return Err(SoleDeviceError::SeveralDevices { names });
        }
    };
    // SAFETY: ash 0.38 offers vkGetPhysicalDeviceQueueFamilyProperties only as an unsafe function. The handle was
    // enumerated from the live instance just above.
    let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
    let family = (families.iter())
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or(SoleDeviceError::NoGraphicsQueue)?;
    Ok((physical, u32::try_from(family)?))
}
