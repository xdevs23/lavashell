// SPDX-License-Identifier: GPL-3.0-only
use crate::image_memory::Sharing;
use crate::{Device, Error};
use ash::vk;

pub(crate) fn check_support(
    device: &Device,
    format: vk::Format,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
    sharing: Sharing,
) -> Result<(), Error> {
    let physical = device.physical_device();
    physical.require_version(vk::API_VERSION_1_1)?;
    let instance = physical.instance().ash();
    check_reported_support(format, extent, usage, sharing, |info, properties| {
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceImageFormatProperties2 only as an unsafe function. The physical
        // device belongs to the live instance. The version check above confirmed Vulkan 1.1, which the call needs. Both
        // chains contain Vulkan 1.1 structures that exist through the call.
        unsafe {
            instance.get_physical_device_image_format_properties2(
                physical.handle(),
                info,
                properties,
            )
        }
        .map_err(Error::ImageSupport)
    })
}

pub(crate) fn check_reported_support(
    format: vk::Format,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
    sharing: Sharing,
    query_driver: impl FnOnce(
        &vk::PhysicalDeviceImageFormatInfo2<'_>,
        &mut vk::ImageFormatProperties2<'_>,
    ) -> Result<(), Error>,
) -> Result<(), Error> {
    let info = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(format)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(usage);
    let mut properties = vk::ImageFormatProperties2::default();
    let (maximum, can_share) = match sharing.handle_type() {
        None => {
            query_driver(&info, &mut properties)?;
            (properties.image_format_properties.max_extent, true)
        }
        Some(handle_type) => {
            let mut external_info =
                vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(handle_type);
            let mut external = vk::ExternalImageFormatProperties::default();
            let mut properties = properties.push_next(&mut external);
            query_driver(&info.push_next(&mut external_info), &mut properties)?;
            let maximum = properties.image_format_properties.max_extent;
            let shared = external.external_memory_properties.external_memory_features;
            (maximum, shared.contains(sharing.required_features()))
        }
    };
    if extent.width > maximum.width || extent.height > maximum.height {
        return Err(Error::ImageExtent);
    }
    if !can_share {
        return Err(Error::DeviceCannotShare);
    }
    Ok(())
}
