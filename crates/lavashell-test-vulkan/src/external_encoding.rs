// SPDX-License-Identifier: GPL-3.0-only
use ash::vk;
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ExternalEncoding {
        Rgba8,
        Rgba16,
        Rgba16Float,
        Ycbcr420TwoPlanes,
    }

    pub const ALL;
}

pub(crate) struct Plane {
    pub(crate) aspect: vk::ImageAspectFlags,
    pub(crate) extent: vk::Extent2D,
    pub(crate) texel_bytes: u32,
}

pub(crate) struct Conversion {
    pub(crate) model: vk::SamplerYcbcrModelConversion,
    pub(crate) range: vk::SamplerYcbcrRange,
}

impl Plane {
    pub(crate) fn bytes(&self) -> Option<usize> {
        let texels = u64::from(self.extent.width).checked_mul(u64::from(self.extent.height))?;
        let bytes = texels.checked_mul(u64::from(self.texel_bytes))?;
        usize::try_from(bytes).ok()
    }
}

impl ExternalEncoding {
    #[must_use]
    pub const fn format(self) -> vk::Format {
        match self {
            Self::Rgba8 => vk::Format::R8G8B8A8_UNORM,
            Self::Rgba16 => vk::Format::R16G16B16A16_UNORM,
            Self::Rgba16Float => vk::Format::R16G16B16A16_SFLOAT,
            Self::Ycbcr420TwoPlanes => vk::Format::G8_B8R8_2PLANE_420_UNORM,
        }
    }

    pub(crate) const fn conversion(self) -> Conversion {
        match self {
            Self::Rgba8 | Self::Rgba16 | Self::Rgba16Float => Conversion {
                model: vk::SamplerYcbcrModelConversion::RGB_IDENTITY,
                range: vk::SamplerYcbcrRange::ITU_FULL,
            },
            Self::Ycbcr420TwoPlanes => Conversion {
                model: vk::SamplerYcbcrModelConversion::YCBCR_709,
                range: vk::SamplerYcbcrRange::ITU_NARROW,
            },
        }
    }

    pub(crate) fn planes(self, extent: vk::Extent2D) -> Option<Vec<Plane>> {
        match self {
            Self::Rgba8 => Some(vec![Plane {
                aspect: vk::ImageAspectFlags::COLOR,
                extent,
                texel_bytes: 4,
            }]),
            Self::Rgba16 | Self::Rgba16Float => Some(vec![Plane {
                aspect: vk::ImageAspectFlags::COLOR,
                extent,
                texel_bytes: 8,
            }]),
            Self::Ycbcr420TwoPlanes
                if !(extent.width.is_multiple_of(2) && extent.height.is_multiple_of(2)) =>
            {
                None
            }
            Self::Ycbcr420TwoPlanes => Some(vec![
                Plane {
                    aspect: vk::ImageAspectFlags::PLANE_0,
                    extent,
                    texel_bytes: 1,
                },
                Plane {
                    aspect: vk::ImageAspectFlags::PLANE_1,
                    extent: vk::Extent2D {
                        width: extent.width / 2,
                        height: extent.height / 2,
                    },
                    texel_bytes: 2,
                },
            ]),
        }
    }
}
