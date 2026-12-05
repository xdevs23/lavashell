// SPDX-License-Identifier: GPL-3.0-only
use ash::vk;
use lavashell_vulkan::{Device, DeviceIdentity, Error, ForeignMemory, ForeignMemoryDescription};
use std::ffi::CStr;
use std::os::fd::{AsRawFd, OwnedFd};

pub struct ProducedForeignMemory {
    fd: OwnedFd,
    description: ForeignMemoryDescription,
    exporter: DeviceIdentity,
    usage: vk::ImageUsageFlags,
}

impl ProducedForeignMemory {
    pub(crate) fn new(
        fd: OwnedFd,
        description: ForeignMemoryDescription,
        exporter: DeviceIdentity,
        usage: vk::ImageUsageFlags,
    ) -> Self {
        Self {
            fd,
            description,
            exporter,
            usage,
        }
    }

    fn describes(&self, info: &vk::MemoryAllocateInfo<'_>) -> bool {
        let type_described = (self.description.memory_type_bits)
            .checked_shr(info.memory_type_index)
            .is_some_and(|bits| bits & 1 == 1);
        info.allocation_size == self.description.allocation_size && type_described
    }
}

// SAFETY: `memory_chain` imports a duplicate of the opaque fd that `ForeignProducer::produce` exported from one
// allocation, after checking that the allocation asks for the size and memory type of that allocation. The descriptor
// keeps the payload alive while it is open, and the driver owns the duplicate once the import succeeds. The producer
// dedicated the allocation to an image it created on a device of the physical device and driver whose identity it
// read into `exporter`, with the extent and format of `description`, the usage in `usage`, and every other parameter
// as `Image` creates an imported image: 2D, one level, one layer, one sample, optimal tiling, exclusive sharing, an
// undefined initial layout and the opaque fd handle type. `admits_import` admits only a device of that identity and
// that usage, so every admitted import creates an image identical to the exported one, which requires the size the
// exported allocation has and allows the memory type it was allocated from. The description holds that exact
// allocation size, a mask of only that memory type, and the format features the physical device reports for that
// format with optimal tiling. `EXTENSIONS` lists the opaque fd import and the foreign queue family that the imported
// image is acquired from.
unsafe impl ForeignMemory for ProducedForeignMemory {
    const EXTENSIONS: &'static [&'static CStr] = &[
        ash::khr::external_memory_fd::NAME,
        ash::ext::queue_family_foreign::NAME,
    ];
    const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags =
        vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

    fn description(&self) -> &ForeignMemoryDescription {
        &self.description
    }

    fn admits_import(&self, importer: &Device, usage: vk::ImageUsageFlags) -> bool {
        let identity = importer.physical_device().identity();
        usage == self.usage && identity.is_ok_and(|identity| identity == self.exporter)
    }

    fn memory_chain(
        &self,
        info: vk::MemoryAllocateInfo<'_>,
        allocate: impl FnOnce(&vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, Error>,
    ) -> Result<vk::DeviceMemory, Error> {
        if !self.describes(&info) {
            return Err(Error::ExportedMemoryMismatch);
        }
        let duplicate = self.fd.try_clone().map_err(Error::DuplicateDescriptor)?;
        let mut import = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(Self::HANDLE_TYPE)
            .fd(duplicate.as_raw_fd());
        let memory = allocate(&info.push_next(&mut import))?;
        std::mem::forget(duplicate);
        Ok(memory)
    }
}
