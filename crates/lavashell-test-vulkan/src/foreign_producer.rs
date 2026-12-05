// SPDX-License-Identifier: GPL-3.0-only
mod commands;
mod exportable_image;
mod produced_image;
mod staged_planes;
mod staging;

use crate::external_encoding::ExternalEncoding;
use crate::produced_memory::ProducedForeignMemory;
use ash::vk;
use commands::ProducerCommands;
use exportable_image::ExportableImageDescription;
use lavashell_vulkan::{
    Device, DeviceIdentity, ExtensionSet, ForeignFormat, ForeignMemoryDescription, Instance,
};
use produced_image::ProducedImage;
use staged_planes::StagedPlanes;
use staging::Staging;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProducerStep {
    CreateDevice,
    QueryImageSupport,
    CreateStagingBuffer,
    AllocateStagingMemory,
    BindStagingMemory,
    MapStagingMemory,
    CreateImage,
    AllocateImageMemory,
    BindImageMemory,
    CreateCommandPool,
    AllocateCommandBuffer,
    BeginCommands,
    EndCommands,
    CreateFence,
    Submit,
    WaitForFence,
    ExportMemory,
}

#[derive(Debug, thiserror::Error)]
pub enum ForeignProducerError {
    #[error(transparent)]
    Vulkan(#[from] lavashell_vulkan::Error),
    #[error("the foreign producer failed at {step:?}")]
    Producer {
        step: ProducerStep,
        #[source]
        source: vk::Result,
    },
    #[error(
        "the produced image needs the transfer destination usage to receive its planes, not only {0:?}"
    )]
    UsageWithoutTransfer(vk::ImageUsageFlags),
    #[error("the extent {0:?} holds no texels")]
    EmptyExtent(vk::Extent2D),
    #[error("the device cannot create an image of {encoding:?} with the usage {usage:?}")]
    UnsupportedImage {
        encoding: ExternalEncoding,
        usage: vk::ImageUsageFlags,
    },
    #[error(
        "the extent {extent:?} exceeds the largest image extent {maximum:?} the device supports"
    )]
    ExtentBeyondSupport {
        extent: vk::Extent2D,
        maximum: vk::Extent3D,
    },
    #[error(
        "the device cannot export the memory of an image of {encoding:?} with the usage {usage:?}"
    )]
    ImageNotExportable {
        encoding: ExternalEncoding,
        usage: vk::ImageUsageFlags,
    },
    #[error("the extent {extent:?} does not divide into the planes of {encoding:?}")]
    PlaneExtent {
        encoding: ExternalEncoding,
        extent: vk::Extent2D,
    },
    #[error(
        "plane {plane} of the image holds {expected:?} bytes, but {given} bytes were given for it"
    )]
    PlaneBytes {
        plane: usize,
        expected: Option<usize>,
        given: usize,
    },
    #[error("the planes of the image hold more bytes than a device size counts")]
    StagedBytes,
    #[error("the planes of the image hold no bytes")]
    NoPlaneBytes,
    #[error("the driver allocated no command buffer")]
    NoCommandBuffer,
    #[error("the device offers no memory type for {0:?}")]
    NoMemoryType(ProducerStep),
}

pub(crate) fn failed_at(step: ProducerStep) -> impl FnOnce(vk::Result) -> ForeignProducerError {
    move |source| ForeignProducerError::Producer { step, source }
}

pub(crate) struct ProducerDevice {
    instance: Arc<Instance>,
    raw: ash::Device,
    family: u32,
}

struct ProducerQueue {
    raw: vk::Queue,
}

pub struct ForeignProducer {
    consumer: Arc<Device>,
    exporter: DeviceIdentity,
    queue: ProducerQueue,
    device: ProducerDevice,
}

impl ForeignProducer {
    pub fn on_device_of(consumer: &Arc<Device>) -> Result<Self, ForeignProducerError> {
        let extensions = [
            ash::khr::external_memory_fd::NAME,
            ash::ext::queue_family_foreign::NAME,
        ];
        consumer
            .physical_device()
            .extensions()?
            .require(&extensions)?;
        let exporter = consumer.physical_device().identity()?;
        let instance = Arc::clone(consumer.instance());
        let family = consumer.queue_family();
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priorities)];
        let names = extensions.map(std::ffi::CStr::as_ptr);
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&names);
        // SAFETY: ash 0.38 offers vkCreateDevice only as an unsafe function. The physical device belongs to the live
        // instance, the queue family exists on it because the consumer device was created with it, the physical
        // device offers both extensions as the check above shows, and the create info with its arrays exists through
        // the call.
        let raw = unsafe {
            instance
                .ash()
                .create_device(consumer.physical_device().handle(), &info, None)
        }
        .map_err(failed_at(ProducerStep::CreateDevice))?;
        // SAFETY: ash 0.38 offers vkGetDeviceQueue only as an unsafe function. The device was created just above with
        // one queue of this family, which is index 0.
        let queue = unsafe { raw.get_device_queue(family, 0) };
        Ok(Self {
            consumer: Arc::clone(consumer),
            exporter,
            queue: ProducerQueue { raw: queue },
            device: ProducerDevice {
                instance,
                raw,
                family,
            },
        })
    }

    pub fn produce(
        &mut self,
        encoding: ExternalEncoding,
        extent: vk::Extent2D,
        usage: vk::ImageUsageFlags,
        planes: &[&[u8]],
    ) -> Result<ProducedForeignMemory, ForeignProducerError> {
        if !usage.contains(vk::ImageUsageFlags::TRANSFER_DST) {
            return Err(ForeignProducerError::UsageWithoutTransfer(usage));
        }
        let exportable =
            ExportableImageDescription::queried(&self.consumer, encoding, extent, usage)?;
        let layouts = (encoding.planes(extent))
            .ok_or(ForeignProducerError::PlaneExtent { encoding, extent })?;
        let staged = StagedPlanes::checked(&layouts, planes)?;
        let staging = Staging::filled(&self.consumer, &self.device, &staged)?;
        let image = ProducedImage::new(&self.consumer, &self.device, &exportable)?;
        let commands = ProducerCommands::new(&self.device)?;
        commands.record_upload(&staging, &image, staged.copies())?;
        commands.submit_and_wait(&mut self.queue)?;
        let description = ForeignMemoryDescription {
            allocation_size: image.allocation_size(),
            memory_type_bits: (image.memory_type_bits()).ok_or(
                ForeignProducerError::NoMemoryType(ProducerStep::AllocateImageMemory),
            )?,
            extent,
            format: self.reported_format(encoding),
        };
        Ok(ProducedForeignMemory::new(
            image.export()?,
            description,
            self.exporter,
            usage,
        ))
    }

    fn reported_format(&self, encoding: ExternalEncoding) -> ForeignFormat {
        let format = encoding.format();
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceFormatProperties only as an unsafe function. The physical device
        // belongs to the live instance.
        let properties = unsafe {
            (self.device.instance.ash()).get_physical_device_format_properties(
                self.consumer.physical_device().handle(),
                format,
            )
        };
        let conversion = encoding.conversion();
        ForeignFormat {
            format,
            external_format: None,
            features: properties.optimal_tiling_features,
            components: vk::ComponentMapping::default(),
            model: conversion.model,
            range: conversion.range,
            chroma_offsets: [vk::ChromaLocation::COSITED_EVEN; 2],
        }
    }
}

impl ProducerDevice {
    pub(crate) fn raw(&self) -> &ash::Device {
        &self.raw
    }

    pub(crate) fn instance(&self) -> &Instance {
        &self.instance
    }

    pub(crate) fn family(&self) -> u32 {
        self.family
    }
}

impl Drop for ProducerDevice {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyDevice only as an unsafe function. Every object the producer created on the
        // device is destroyed when `produce` returns, after the fence of its only submission signaled, so the device
        // holds no object and runs no work.
        unsafe { self.raw.destroy_device(None) };
    }
}
