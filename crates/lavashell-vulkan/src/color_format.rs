// SPDX-License-Identifier: GPL-3.0-only
use crate::ImageFormat;
use ash::vk;
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ColorFormat {
        R8Unorm,
        R16Sfloat,
        R8G8B8A8Unorm,
        R8G8B8A8Srgb,
        B8G8R8A8Unorm,
        B8G8R8A8Srgb,
        A2B10G10R10UnormPack32,
        A2R10G10B10UnormPack32,
        R16G16B16A16Unorm,
        R16G16B16A16Sfloat,
        R32G32B32A32Sfloat,
    }

    pub(crate) const ALL;
}

impl ColorFormat {
    pub(crate) fn of(format: ImageFormat) -> Option<Self> {
        (Self::ALL.into_iter()).find(|color| ImageFormat::Known(color.format()) == format)
    }

    #[must_use]
    pub const fn format(self) -> vk::Format {
        match self {
            Self::R8Unorm => vk::Format::R8_UNORM,
            Self::R16Sfloat => vk::Format::R16_SFLOAT,
            Self::R8G8B8A8Unorm => vk::Format::R8G8B8A8_UNORM,
            Self::R8G8B8A8Srgb => vk::Format::R8G8B8A8_SRGB,
            Self::B8G8R8A8Unorm => vk::Format::B8G8R8A8_UNORM,
            Self::B8G8R8A8Srgb => vk::Format::B8G8R8A8_SRGB,
            Self::A2B10G10R10UnormPack32 => vk::Format::A2B10G10R10_UNORM_PACK32,
            Self::A2R10G10B10UnormPack32 => vk::Format::A2R10G10B10_UNORM_PACK32,
            Self::R16G16B16A16Unorm => vk::Format::R16G16B16A16_UNORM,
            Self::R16G16B16A16Sfloat => vk::Format::R16G16B16A16_SFLOAT,
            Self::R32G32B32A32Sfloat => vk::Format::R32G32B32A32_SFLOAT,
        }
    }

    // https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#formats-compatibility
    #[must_use]
    pub const fn texel_bytes(self) -> u32 {
        match self {
            Self::R8Unorm => 1,
            Self::R16Sfloat => 2,
            Self::R8G8B8A8Unorm
            | Self::R8G8B8A8Srgb
            | Self::B8G8R8A8Unorm
            | Self::B8G8R8A8Srgb
            | Self::A2B10G10R10UnormPack32
            | Self::A2R10G10B10UnormPack32 => 4,
            Self::R16G16B16A16Unorm | Self::R16G16B16A16Sfloat => 8,
            Self::R32G32B32A32Sfloat => 16,
        }
    }
}
