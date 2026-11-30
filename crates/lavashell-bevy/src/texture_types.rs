// SPDX-License-Identifier: GPL-3.0-only

use crate::Error;
use ash::vk;
use lavashell_vulkan::ImageDescription;

struct UsageMapping {
    texture: wgpu::TextureUsages,
    hal: wgpu::TextureUses,
    image: vk::ImageUsageFlags,
}

struct FormatMapping {
    texture: wgpu::TextureFormat,
    image: vk::Format,
    color_space: vk::ColorSpaceKHR,
}

const fn format(
    texture: wgpu::TextureFormat,
    image: vk::Format,
    color_space: vk::ColorSpaceKHR,
) -> FormatMapping {
    FormatMapping {
        texture,
        image,
        color_space,
    }
}

static FORMAT_MAPPINGS: [FormatMapping; 5] = [
    format(
        wgpu::TextureFormat::Rgba8Unorm,
        vk::Format::R8G8B8A8_UNORM,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
    ),
    format(
        wgpu::TextureFormat::Rgba8UnormSrgb,
        vk::Format::R8G8B8A8_SRGB,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
    ),
    format(
        wgpu::TextureFormat::Bgra8Unorm,
        vk::Format::B8G8R8A8_UNORM,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
    ),
    format(
        wgpu::TextureFormat::Bgra8UnormSrgb,
        vk::Format::B8G8R8A8_SRGB,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
    ),
    format(
        wgpu::TextureFormat::Rgba16Float,
        vk::Format::R16G16B16A16_SFLOAT,
        vk::ColorSpaceKHR::EXTENDED_SRGB_LINEAR_EXT,
    ),
];

static USAGE_MAPPINGS: [UsageMapping; 5] = [
    UsageMapping {
        texture: wgpu::TextureUsages::RENDER_ATTACHMENT,
        hal: wgpu::TextureUses::COLOR_TARGET,
        image: vk::ImageUsageFlags::COLOR_ATTACHMENT,
    },
    UsageMapping {
        texture: wgpu::TextureUsages::TEXTURE_BINDING,
        hal: wgpu::TextureUses::RESOURCE,
        image: vk::ImageUsageFlags::SAMPLED,
    },
    UsageMapping {
        texture: wgpu::TextureUsages::COPY_SRC,
        hal: wgpu::TextureUses::COPY_SRC,
        image: vk::ImageUsageFlags::TRANSFER_SRC,
    },
    UsageMapping {
        texture: wgpu::TextureUsages::COPY_DST,
        hal: wgpu::TextureUses::COPY_DST,
        image: vk::ImageUsageFlags::TRANSFER_DST,
    },
    UsageMapping {
        texture: wgpu::TextureUsages::STORAGE_BINDING,
        hal: wgpu::TextureUses::STORAGE_READ_WRITE,
        image: vk::ImageUsageFlags::STORAGE,
    },
];

pub(crate) fn image_description(
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
    extent: vk::Extent2D,
) -> Result<ImageDescription, Error> {
    Ok(ImageDescription {
        format: vulkan_format(format)?,
        extent,
        usage: vulkan_usage(usage)?,
    })
}

pub(crate) fn vulkan_format(format: wgpu::TextureFormat) -> Result<vk::Format, Error> {
    format_mapping(format).map(|mapping| mapping.image)
}

pub(crate) fn color_space(format: wgpu::TextureFormat) -> Result<vk::ColorSpaceKHR, Error> {
    format_mapping(format).map(|mapping| mapping.color_space)
}

fn format_mapping(format: wgpu::TextureFormat) -> Result<&'static FormatMapping, Error> {
    (FORMAT_MAPPINGS.iter())
        .find(|mapping| mapping.texture == format)
        .ok_or(Error::TextureFormat(format))
}

pub(crate) fn vulkan_usage(usage: wgpu::TextureUsages) -> Result<vk::ImageUsageFlags, Error> {
    let mappings = mappings_in(usage)?;
    Ok(mappings.fold(vk::ImageUsageFlags::empty(), |all, mapping| {
        all | mapping.image
    }))
}

pub(crate) fn hal_uses(usage: wgpu::TextureUsages) -> Result<wgpu::TextureUses, Error> {
    let mappings = mappings_in(usage)?;
    Ok(mappings.fold(wgpu::TextureUses::empty(), |all, mapping| all | mapping.hal))
}

fn mappings_in(
    usage: wgpu::TextureUsages,
) -> Result<impl Iterator<Item = &'static UsageMapping>, Error> {
    let unmapped =
        (USAGE_MAPPINGS.iter()).fold(usage, |rest, mapping| rest.difference(mapping.texture));
    if !unmapped.is_empty() {
        return Err(Error::UnsupportedUsage(unmapped));
    }
    Ok(USAGE_MAPPINGS
        .iter()
        .filter(move |mapping| usage.contains(mapping.texture)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usage_without_a_vulkan_usage_is_an_error() {
        let atomic = wgpu::TextureUsages::STORAGE_ATOMIC;
        let refused = vulkan_usage(wgpu::TextureUsages::COPY_SRC | atomic);
        assert!(matches!(refused, Err(Error::UnsupportedUsage(bits)) if bits == atomic));
    }

    #[test]
    fn a_format_without_a_vulkan_target_is_an_error() {
        assert!(matches!(
            vulkan_format(wgpu::TextureFormat::R8Unorm),
            Err(Error::TextureFormat(wgpu::TextureFormat::R8Unorm))
        ));
    }
}
