// SPDX-License-Identifier: GPL-3.0-only
use super::{ForeignProducerError, ProducerStep, failed_at};
use crate::external_encoding::ExternalEncoding;
use ash::vk;
use lavashell_vulkan::Device;

pub(super) const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags =
    vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

pub(super) struct ExportableImageDescription {
    encoding: ExternalEncoding,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
}

impl ExportableImageDescription {
    pub(super) fn queried(
        consumer: &Device,
        encoding: ExternalEncoding,
        extent: vk::Extent2D,
        usage: vk::ImageUsageFlags,
    ) -> Result<Self, ForeignProducerError> {
        if extent.width == 0 || extent.height == 0 {
            return Err(ForeignProducerError::EmptyExtent(extent));
        }
        let described = Self {
            encoding,
            extent,
            usage,
        };
        let create = described.create_info();
        let mut external_info =
            vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(HANDLE_TYPE);
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(create.format)
            .ty(create.image_type)
            .tiling(create.tiling)
            .usage(create.usage)
            .flags(create.flags)
            .push_next(&mut external_info);
        let mut external = vk::ExternalImageFormatProperties::default();
        let mut properties = vk::ImageFormatProperties2::default().push_next(&mut external);
        let physical = consumer.physical_device();
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceImageFormatProperties2 only as an unsafe function. The physical
        // device belongs to the live instance of the consumer. `ForeignProducer::on_device_of` read the identity of
        // this physical device, which `PhysicalDevice::identity` reads only with Vulkan 1.1 on the instance and the
        // device, the version the call needs. Both chains contain Vulkan 1.1 structures that exist through the call.
        let queried = unsafe {
            physical
                .instance()
                .ash()
                .get_physical_device_image_format_properties2(
                    physical.handle(),
                    &info,
                    &mut properties,
                )
        };
        match queried {
            Ok(()) => {}
            Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => {
                return Err(ForeignProducerError::UnsupportedImage { encoding, usage });
            }
            Err(failure) => return Err(failed_at(ProducerStep::QueryImageSupport)(failure)),
        }
        let maximum = properties.image_format_properties.max_extent;
        if extent.width > maximum.width || extent.height > maximum.height {
            return Err(ForeignProducerError::ExtentBeyondSupport { extent, maximum });
        }
        let features = external.external_memory_properties.external_memory_features;
        if !features.contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE) {
            return Err(ForeignProducerError::ImageNotExportable { encoding, usage });
        }
        Ok(described)
    }

    pub(super) fn create_info(&self) -> vk::ImageCreateInfo<'static> {
        vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(self.encoding.format())
            .extent(self.extent.into())
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(self.usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
    }
}
