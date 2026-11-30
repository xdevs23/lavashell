// SPDX-License-Identifier: GPL-3.0-only
use crate::commands::FOREIGN;
use crate::image_memory::{Allocation, ImageMemory, Sharing};
use crate::memory_type::{MemoryNeeds, find_memory_type};
use crate::{
    Device, DeviceIdentity, Error, Image, ImageFormat, ImageState, QueueFamily, ResidentImage,
};
use ash::vk;
use lavashell_enum_values::enum_with_values;
use std::ffi::CStr;
use std::num::NonZeroU64;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignHandle {
    HardwareBuffer,
    DmaBuf,
    OpaqueFd {
        exporter: DeviceIdentity,
        usage: vk::ImageUsageFlags,
    },
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ForeignSampling {
        ReportedFormat,
        ExternalFormat,
    }

    pub(crate) const ALL;
}

#[derive(Clone, Copy, Debug)]
pub struct ForeignFormat {
    pub format: vk::Format,
    pub external_format: Option<NonZeroU64>,
    pub features: vk::FormatFeatureFlags,
    pub components: vk::ComponentMapping,
    pub model: vk::SamplerYcbcrModelConversion,
    pub range: vk::SamplerYcbcrRange,
    pub chroma_offsets: [vk::ChromaLocation; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct ForeignMemoryDescription {
    pub handle: ForeignHandle,
    pub allocation_size: vk::DeviceSize,
    pub memory_type_bits: u32,
    pub extent: vk::Extent2D,
    pub format: ForeignFormat,
}

#[derive(Clone, Copy, Debug)]
pub struct ImportableForeign {
    sampling: ForeignSampling,
}

impl ForeignHandle {
    fn handle_type(self) -> vk::ExternalMemoryHandleTypeFlags {
        match self {
            Self::HardwareBuffer => {
                vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID
            }
            Self::DmaBuf => vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
            Self::OpaqueFd { .. } => vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD,
        }
    }

    pub(crate) fn require_identical_image(
        self,
        importer: impl FnOnce() -> Result<DeviceIdentity, Error>,
        requested: vk::ImageUsageFlags,
    ) -> Result<(), Error> {
        let Self::OpaqueFd { exporter, usage } = self else {
            return Ok(());
        };
        importer()?.require_exporter(exporter)?;
        if requested != usage {
            return Err(Error::ForeignUsage {
                exported: usage,
                requested,
            });
        }
        Ok(())
    }
}

impl ForeignMemoryDescription {
    pub fn importable(&self, sampling: ForeignSampling) -> Result<ImportableForeign, Error> {
        self.image_format(sampling)
            .map(|_| ImportableForeign { sampling })
    }

    fn image_format(&self, sampling: ForeignSampling) -> Result<ForeignImageFormat, Error> {
        if self.memory_type_bits == 0 {
            return Err(Error::ForeignWithoutMemoryType);
        }
        match sampling {
            ForeignSampling::ReportedFormat if self.format.format == vk::Format::UNDEFINED => {
                Err(Error::ForeignWithoutFormat)
            }
            ForeignSampling::ReportedFormat => Ok(ForeignImageFormat::Known(self.format.format)),
            ForeignSampling::ExternalFormat => (self.format.external_format)
                .map(ForeignImageFormat::External)
                .ok_or(Error::ForeignWithoutExternalFormat),
        }
    }

    fn requirements(
        &self,
        read: impl FnOnce() -> vk::MemoryRequirements,
    ) -> vk::MemoryRequirements {
        match self.handle {
            ForeignHandle::HardwareBuffer => vk::MemoryRequirements {
                size: self.allocation_size,
                alignment: 1,
                memory_type_bits: self.memory_type_bits,
            },
            ForeignHandle::DmaBuf | ForeignHandle::OpaqueFd { .. } => read(),
        }
    }
}

#[derive(Clone, Copy)]
enum ForeignImageFormat {
    Known(vk::Format),
    External(NonZeroU64),
}

/// # Safety
/// The structure chained by `memory_chain` imports one live allocation through the handle in `description`. The other
/// fields in `description` describe that allocation as the driver reports it. Every chained structure lives through the
/// call that receives the chain. For [`ForeignHandle::OpaqueFd`], the allocation is dedicated to an image created on
/// the physical device and driver the handle names, with the extent and format of `description`, the usage of the
/// handle, and every other parameter as [`Image`] creates the imported image. The memory type bits then contain only
/// the memory type of that allocation, and the allocation size is its exact size.
pub unsafe trait ForeignMemory {
    const EXTENSIONS: &'static [&'static CStr];

    fn description(&self) -> &ForeignMemoryDescription;

    fn memory_chain(
        &self,
        info: vk::MemoryAllocateInfo<'_>,
        allocate: impl FnOnce(&vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, Error>,
    ) -> Result<vk::DeviceMemory, Error>;
}

struct Imported<'a, M> {
    memory: &'a M,
    external_format: Option<NonZeroU64>,
}

impl ResidentImage {
    pub fn import_foreign<M: ForeignMemory>(
        device: &Arc<Device>,
        memory: &M,
        importable: &ImportableForeign,
        usage: vk::ImageUsageFlags,
        resting: vk::ImageLayout,
    ) -> Result<Self, Error> {
        let description = memory.description();
        let (format, external_format) = match description.image_format(importable.sampling)? {
            ForeignImageFormat::Known(format) => (ImageFormat::Known(format), None),
            ForeignImageFormat::External(_) if usage != vk::ImageUsageFlags::SAMPLED => {
                return Err(Error::ExternalFormatUsage(usage));
            }
            ForeignImageFormat::External(format) => (ImageFormat::External(format), Some(format)),
        };
        (description.handle)
            .require_identical_image(|| device.physical_device().identity(), usage)?;
        let imported = Imported {
            memory,
            external_format,
        };
        let image = Image::create(device, format, description.extent, usage, &imported)?;
        let resting = ImageState::new(resting, QueueFamily::Device);
        Ok(Self::found_in(Arc::new(image), resting, FOREIGN))
    }
}

// SAFETY: `ForeignMemory` binds the memory chain, the handle, the allocation size, the memory type bits, the extent and
// the formats from its description to the imported allocation. `allocation` returns that allocation size, and a memory
// type among the described bits that the image requirements allow. The image requirements are read only for a handle
// whose image may report them before it is bound. `import_foreign` creates an image in a known format only in the
// described format. It creates an image in an external format only for sampling, and `image_chain` chains the described
// external format exactly for that image. For an opaque fd, which Vulkan imports only into an image identical to the
// one its allocation is dedicated to, `import_foreign` refuses a device on another physical device or driver than the
// handle names, and a usage other than the handle names. The image then matches the exported one in every parameter,
// since `Image` creates both with the same extent, format, usage, tiling, sharing and handle type, and dedicates the
// allocation to it.
unsafe impl<M: ForeignMemory> ImageMemory for Imported<'_, M> {
    fn sharing(&self) -> Sharing {
        Sharing::Import(self.memory.description().handle.handle_type())
    }

    fn required_extensions(&self) -> &'static [&'static CStr] {
        M::EXTENSIONS
    }

    fn allocation(
        &self,
        device: &Device,
        requirements: impl FnOnce() -> vk::MemoryRequirements,
    ) -> Result<Allocation, Error> {
        let description = self.memory.description();
        let requirements = description.requirements(requirements);
        if requirements.size > description.allocation_size {
            return Err(Error::ExportedMemoryMismatch);
        }
        let allowed_types = requirements.memory_type_bits & description.memory_type_bits;
        let needs = MemoryNeeds::preferring_device_local(vk::MemoryPropertyFlags::empty());
        let memory_type =
            find_memory_type(device, allowed_types, needs).ok_or(Error::NoMemoryType)?;
        Ok(Allocation {
            size: description.allocation_size,
            memory_type,
        })
    }

    fn memory_chain(
        &self,
        info: vk::MemoryAllocateInfo<'_>,
        allocate: impl FnOnce(&vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, Error>,
    ) -> Result<vk::DeviceMemory, Error> {
        self.memory.memory_chain(info, allocate)
    }

    fn image_chain(
        &self,
        info: vk::ImageCreateInfo<'_>,
        create: impl FnOnce(&vk::ImageCreateInfo<'_>) -> Result<vk::Image, Error>,
    ) -> Result<vk::Image, Error> {
        match self.external_format {
            None => create(&info),
            Some(format) => {
                let mut external =
                    vk::ExternalFormatANDROID::default().external_format(format.get());
                create(&info.push_next(&mut external))
            }
        }
    }
}
