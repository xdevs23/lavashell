// SPDX-License-Identifier: GPL-3.0-only
use super::buffer::host_buffer;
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

pub(super) fn whole() -> Result<CopyRegion, TestError> {
    Ok(CopyRegion::at_origin(extent(4, 4)?))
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
    let copied = recording.copy_image(&image, &image, CopyRegion::at_origin(extent(4, 4)?));
    assert!(matches!(copied, Err(Error::Copy(CopyError::WithinImage))));
    Ok(())
}

#[test]
fn a_copy_fails_between_two_formats() -> Result<(), TestError> {
    let device = device()?;
    let source = image(&device, vk::Format::R8G8B8A8_UNORM, TRANSFER)?;
    let destination = image(&device, vk::Format::B8G8R8A8_UNORM, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image(&source, &destination, CopyRegion::at_origin(extent(4, 4)?));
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
    let copied = recording.copy_image(&source, &destination, CopyRegion::at_origin(extent(5, 4)?));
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
    let copied = recording.copy_image(&source, &destination, CopyRegion::at_origin(extent(4, 4)?));
    assert!(matches!(
        copied,
        Err(Error::ImageUsage {
            required: vk::ImageUsageFlags::TRANSFER_SRC,
            usage: vk::ImageUsageFlags::TRANSFER_DST,
        })
    ));
    Ok(())
}

pub(super) const RED: [u8; 4] = [255, 0, 0, 255];
pub(super) const GREEN: [u8; 4] = [0, 255, 0, 255];

pub(super) fn unorm(color: [u8; 4]) -> [f32; 4] {
    color.map(|channel| f32::from(channel) / 255.0)
}

pub(super) fn clear_value(color: [u8; 4]) -> vk::ClearColorValue {
    vk::ClearColorValue {
        float32: unorm(color),
    }
}

pub(super) fn read_back(
    mut recording: Recording,
    image: &Arc<Image>,
) -> Result<Vec<u8>, TestError> {
    let device = recording.device().clone();
    let uses = BufferUses::new([BufferUse::TransferDestination]);
    let buffer = host_buffer(&device, 64, uses, BufferMemoryKind::HostReadback)?;
    recording.copy_image_to_buffer(image, &buffer, whole()?)?;
    let _commands: Commands = recording.finish()?.submit()?.reclaim()?;
    Ok(buffer.read(0, 64)?)
}

#[test]
fn a_readback_returns_the_color_of_the_last_clear_in_the_same_layout() -> Result<(), TestError> {
    let device = device()?;
    let image = image(&device, vk::Format::R8G8B8A8_UNORM, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    recording.clear(&image, clear_value(RED))?;
    recording.clear(&image, clear_value(GREEN))?;
    assert_eq!(read_back(recording, &image)?, GREEN.repeat(16));
    Ok(())
}

#[test]
fn a_copy_carries_the_copied_extent_of_the_source_into_the_destination() -> Result<(), TestError> {
    let device = device()?;
    let format = vk::Format::R8G8B8A8_UNORM;
    let source = image(&device, format, TRANSFER)?;
    let destination = image(&device, format, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&source, vk::ImageLayout::GENERAL)?;
    recording.discard(&destination, vk::ImageLayout::GENERAL)?;
    recording.clear(&source, clear_value(RED))?;
    recording.clear(&destination, clear_value(GREEN))?;
    recording.copy_image(&source, &destination, CopyRegion::at_origin(extent(2, 4)?))?;
    let row = [RED, RED, GREEN, GREEN].concat();
    assert_eq!(read_back(recording, &destination)?, row.repeat(4));
    Ok(())
}

fn region(x: u32, y: u32, width: u32, height: u32) -> Result<CopyRegion, TestError> {
    Ok(CopyRegion {
        x,
        y,
        extent: extent(width, height)?,
    })
}

#[test]
fn a_copy_carries_a_region_of_the_source_to_the_same_place_in_the_destination()
-> Result<(), TestError> {
    let device = device()?;
    let format = vk::Format::R8G8B8A8_UNORM;
    let source = image(&device, format, TRANSFER)?;
    let destination = image(&device, format, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&source, vk::ImageLayout::GENERAL)?;
    recording.discard(&destination, vk::ImageLayout::GENERAL)?;
    recording.clear(&source, clear_value(RED))?;
    recording.clear(&destination, clear_value(GREEN))?;
    recording.copy_image(&source, &destination, region(1, 2, 2, 1)?)?;
    let marked = [GREEN, RED, RED, GREEN].concat();
    let expected = [GREEN.repeat(8), marked, GREEN.repeat(4)].concat();
    assert_eq!(read_back(recording, &destination)?, expected);
    Ok(())
}

#[test]
fn a_copy_fails_for_a_region_that_ends_outside_an_image() -> Result<(), TestError> {
    let device = device()?;
    let format = vk::Format::R8G8B8A8_UNORM;
    let source = image(&device, format, TRANSFER)?;
    let destination = image(&device, format, TRANSFER)?;
    let mut recording = Commands::new(&device)?.record()?;
    let reaching_out = region(3, 0, 2, 4)?;
    let copied = recording.copy_image(&source, &destination, reaching_out);
    assert!(matches!(
        copied,
        Err(Error::Copy(CopyError::OutsideImage { region, .. })) if region == reaching_out
    ));
    Ok(())
}

#[test]
fn rows_written_into_an_image_from_a_buffer_read_back_into_a_buffer_unchanged()
-> Result<(), TestError> {
    let device = device()?;
    let image = image(&device, vk::Format::R8G8B8A8_UNORM, TRANSFER)?;
    let rows = region(0, 1, 4, 2)?;
    let uploaded = (0..32).collect::<Vec<u8>>();
    let uses = BufferUses::new([BufferUse::TransferSource]);
    let upload = host_buffer(&device, 32, uses, BufferMemoryKind::HostUpload)?;
    upload.write(0, &uploaded)?;
    let uses = BufferUses::new([BufferUse::TransferDestination]);
    let readback = host_buffer(&device, 32, uses, BufferMemoryKind::HostReadback)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    recording.copy_buffer_to_image(&upload, &image, rows)?;
    recording.copy_image_to_buffer(&image, &readback, rows)?;
    let _commands: Commands = recording.finish()?.submit()?.reclaim()?;
    assert_eq!(readback.read(0, 32)?, uploaded);
    Ok(())
}
