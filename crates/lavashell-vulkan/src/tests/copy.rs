// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::num::NonZeroU32;

const TRANSFER: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::TRANSFER_SRC.as_raw() | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

pub(super) fn image(
    device: &Arc<Device>,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
) -> Result<Arc<Image>, TestError> {
    let extent = vk::Extent2D {
        width: 4,
        height: 4,
    };
    let description = ImageDescription {
        format,
        extent,
        usage,
    };
    Ok(Image::new(device, &description)?)
}

pub(super) fn extent(width: u32, height: u32) -> Result<CopyExtent, TestError> {
    let width = NonZeroU32::try_from(width).map_err(TestError::Extent)?;
    let height = NonZeroU32::try_from(height).map_err(TestError::Extent)?;
    Ok(CopyExtent { width, height })
}

#[test]
fn a_copy_fails_for_one_image_on_both_sides() -> Result<(), TestError> {
    let device = device()?;
    let image = image(&device, vk::Format::R8G8B8A8_UNORM, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    let copied = recording.copy_image(&image, &image, extent(4, 4)?);
    assert!(matches!(copied, Err(Error::Copy(CopyError::WithinImage))));
    Ok(())
}

#[test]
fn a_copy_fails_between_two_formats() -> Result<(), TestError> {
    let device = device()?;
    let source = image(&device, vk::Format::R8G8B8A8_UNORM, TRANSFER)?;
    let destination = image(&device, vk::Format::B8G8R8A8_UNORM, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image(&source, &destination, extent(4, 4)?);
    assert!(matches!(
        copied,
        Err(Error::Copy(CopyError::Formats {
            source_format: ImageFormat::Known(vk::Format::R8G8B8A8_UNORM),
            destination_format: ImageFormat::Known(vk::Format::B8G8R8A8_UNORM),
        }))
    ));
    Ok(())
}

#[test]
fn a_copy_fails_for_an_extent_larger_than_an_image() -> Result<(), TestError> {
    let device = device()?;
    let format = vk::Format::R8G8B8A8_UNORM;
    let source = image(&device, format, TRANSFER)?;
    let destination = image(&device, format, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image(&source, &destination, extent(5, 4)?);
    assert!(matches!(
        copied,
        Err(Error::Copy(CopyError::OutsideImage {
            image: vk::Extent2D {
                width: 4,
                height: 4
            },
            ..
        }))
    ));
    Ok(())
}

#[test]
fn a_copy_fails_from_an_image_without_the_transfer_source_usage() -> Result<(), TestError> {
    let device = device()?;
    let format = vk::Format::R8G8B8A8_UNORM;
    let source = image(&device, format, vk::ImageUsageFlags::TRANSFER_DST)?;
    let destination = image(&device, format, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image(&source, &destination, extent(4, 4)?);
    assert!(matches!(
        copied,
        Err(Error::ImageUsage {
            required: vk::ImageUsageFlags::TRANSFER_SRC,
            usage: vk::ImageUsageFlags::TRANSFER_DST,
        })
    ));
    Ok(())
}
