// SPDX-License-Identifier: GPL-3.0-only
use crate::{Device, Error};
use ash::vk;
use std::ffi::CStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Allocation {
    pub size: vk::DeviceSize,
    pub memory_type: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sharing {
    Private,
    Export(vk::ExternalMemoryHandleTypeFlags),
    Import(vk::ExternalMemoryHandleTypeFlags),
}

impl Sharing {
    pub(crate) fn handle_type(self) -> Option<vk::ExternalMemoryHandleTypeFlags> {
        match self {
            Self::Private => None,
            Self::Export(handle_type) | Self::Import(handle_type) => Some(handle_type),
        }
    }

    pub(crate) fn required_features(self) -> vk::ExternalMemoryFeatureFlags {
        match self {
            Self::Private => vk::ExternalMemoryFeatureFlags::empty(),
            Self::Export(_) => vk::ExternalMemoryFeatureFlags::EXPORTABLE,
            Self::Import(_) => vk::ExternalMemoryFeatureFlags::IMPORTABLE,
        }
    }
}

/// # Safety
/// For [`Sharing::Import`], the structure chained by `memory_chain` imports one live allocation of that handle type.
/// `allocation` returns the size of that allocation and a memory type that the driver reports for it. For an image in
/// an external format, `image_chain` chains the external format that the driver reports for the allocation. Every
/// chained structure lives through the call that receives the chain.
pub(crate) unsafe trait ImageMemory {
    fn sharing(&self) -> Sharing;

    fn required_extensions(&self) -> &'static [&'static CStr];

    fn allocation(
        &self,
        device: &Device,
        requirements: impl FnOnce() -> vk::MemoryRequirements,
    ) -> Result<Allocation, Error>;

    fn memory_chain(
        &self,
        info: vk::MemoryAllocateInfo<'_>,
        allocate: impl FnOnce(&vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, Error>,
    ) -> Result<vk::DeviceMemory, Error>;

    fn image_chain(
        &self,
        info: vk::ImageCreateInfo<'_>,
        create: impl FnOnce(&vk::ImageCreateInfo<'_>) -> Result<vk::Image, Error>,
    ) -> Result<vk::Image, Error> {
        create(&info)
    }
}
