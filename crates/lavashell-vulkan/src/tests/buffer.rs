// SPDX-License-Identifier: GPL-3.0-only
use super::copy::{image, region, whole};
use super::*;
use lavashell_enum_values::FlagSet;
use std::num::NonZeroU64;

pub(super) fn host_buffer(
    device: &Arc<Device>,
    size: u64,
    uses: BufferUses,
    memory: BufferMemoryKind,
) -> Result<Arc<Buffer>, TestError> {
    let size = NonZeroU64::try_from(size).map_err(TestError::BufferSize)?;
    let description = BufferDescription { size, uses, memory };
    Ok(Buffer::new(device, description)?)
}

fn readback_buffer(device: &Arc<Device>, size: u64) -> Result<Arc<Buffer>, TestError> {
    let uses = BufferUses::new([BufferUse::TransferDestination]);
    host_buffer(device, size, uses, BufferMemoryKind::HostReadback)
}

#[test]
fn a_host_buffer_reads_back_what_the_host_writes_into_it() -> Result<(), TestError> {
    let device = device()?;
    for memory in [BufferMemoryKind::HostUpload, BufferMemoryKind::HostReadback] {
        let uses = BufferUses::new([BufferUse::TransferSource]);
        let buffer = host_buffer(&device, 16, uses, memory)?;
        buffer.write(4, &[1, 2, 3, 4])?;
        assert_eq!(buffer.read(4, 4)?, [1, 2, 3, 4], "{memory:?}");
    }
    Ok(())
}

#[test]
fn a_device_local_buffer_refuses_every_host_access() -> Result<(), TestError> {
    let uses = BufferUses::new([BufferUse::TransferSource]);
    let device = device()?;
    let buffer = host_buffer(&device, 16, uses, BufferMemoryKind::DeviceLocal)?;
    assert!(matches!(
        buffer.write(0, &[1, 2, 3, 4]),
        Err(BufferError::DeviceLocal)
    ));
    assert!(matches!(buffer.read(0, 4), Err(BufferError::DeviceLocal)));
    Ok(())
}

#[test]
fn a_host_access_fails_outside_the_buffer() -> Result<(), TestError> {
    let device = device()?;
    let buffer = readback_buffer(&device, 16)?;
    assert!(matches!(
        buffer.write(14, &[5, 6, 7, 8]),
        Err(BufferError::Range {
            offset: 14,
            length: 4,
            size: 16
        })
    ));
    assert!(matches!(
        buffer.read(usize::MAX, 2),
        Err(BufferError::Range {
            offset: usize::MAX,
            length: 2,
            size: 16
        })
    ));
    Ok(())
}

#[test]
fn a_buffer_fails_without_a_use() -> Result<(), TestError> {
    let device = device()?;
    let created = host_buffer(
        &device,
        16,
        BufferUses::default(),
        BufferMemoryKind::HostUpload,
    );
    assert!(matches!(
        created,
        Err(TestError::Buffer(BufferError::WithoutUse))
    ));
    Ok(())
}

#[test]
fn a_host_access_fails_while_a_pending_submission_uses_the_buffer() -> Result<(), TestError> {
    let device = device()?;
    let image = image(
        &device,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_SRC,
    )?;
    let buffer = readback_buffer(&device, 64)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    recording.copy_image_to_buffer(&image, &buffer, whole()?)?;
    let submitted = recording.finish()?.submit()?;
    assert!(matches!(buffer.write(0, &[1]), Err(BufferError::InUse)));
    assert!(matches!(buffer.read(0, 1), Err(BufferError::InUse)));
    let _commands: Commands = submitted.reclaim()?;
    assert_eq!(buffer.read(0, 1)?.len(), 1);
    Ok(())
}

#[test]
fn a_readback_fails_into_a_buffer_without_room_for_the_image() -> Result<(), TestError> {
    let device = device()?;
    let image = image(
        &device,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_SRC,
    )?;
    let buffer = readback_buffer(&device, 16)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    let copied = recording.copy_image_to_buffer(&image, &buffer, whole()?);
    assert!(matches!(
        copied,
        Err(Error::Copy(CopyError::BufferSize {
            extent,
            texel_bytes: 4,
            buffer_offset: 0,
            size,
        })) if size.get() == 16 && CopyRegion::at_origin(extent) == whole()?
    ));
    Ok(())
}

#[test]
fn a_readback_fails_from_an_image_outside_the_color_formats() -> Result<(), TestError> {
    let device = device()?;
    let image = image(
        &device,
        vk::Format::D32_SFLOAT,
        vk::ImageUsageFlags::TRANSFER_SRC,
    )?;
    let buffer = readback_buffer(&device, 64)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image_to_buffer(&image, &buffer, whole()?);
    assert!(matches!(
        copied,
        Err(Error::Copy(CopyError::UnreadableFormat(
            ImageFormat::Known(vk::Format::D32_SFLOAT)
        )))
    ));
    Ok(())
}

#[test]
fn a_readback_fails_from_an_image_without_the_transfer_source_usage() -> Result<(), TestError> {
    let device = device()?;
    let image = image(
        &device,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_DST,
    )?;
    let buffer = readback_buffer(&device, 64)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image_to_buffer(&image, &buffer, whole()?);
    assert!(matches!(
        copied,
        Err(Error::ImageUsage {
            required: vk::ImageUsageFlags::TRANSFER_SRC,
            usage: vk::ImageUsageFlags::TRANSFER_DST,
        })
    ));
    Ok(())
}

#[test]
fn a_readback_fails_for_a_region_that_ends_outside_the_image() -> Result<(), TestError> {
    let device = device()?;
    let image = image(
        &device,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_SRC,
    )?;
    let buffer = readback_buffer(&device, 64)?;
    let mut recording = Commands::new(&device)?.record()?;
    let reaching_out = region(3, 0, 2, 4)?;
    let copied = recording.copy_image_to_buffer(&image, &buffer, reaching_out);
    assert!(matches!(
        copied,
        Err(Error::Copy(CopyError::OutsideImage { region, image: vk::Extent2D { width: 4, height: 4 } }))
            if region == reaching_out
    ));
    Ok(())
}

#[test]
fn a_readback_fails_into_a_buffer_without_the_transfer_destination_use() -> Result<(), TestError> {
    let device = device()?;
    let image = image(
        &device,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_SRC,
    )?;
    let uses = BufferUses::new([BufferUse::Storage]);
    let buffer = host_buffer(&device, 64, uses, BufferMemoryKind::HostReadback)?;
    let mut recording = Commands::new(&device)?.record()?;
    let copied = recording.copy_image_to_buffer(&image, &buffer, whole()?);
    assert!(matches!(
        copied,
        Err(Error::Buffer(BufferError::Use {
            required: BufferUse::TransferDestination,
            uses,
        })) if uses == BufferUses::new([BufferUse::Storage])
    ));
    Ok(())
}

#[test]
fn the_device_counts_the_memory_of_buffers_and_images_while_they_live() -> Result<(), TestError> {
    let device = device()?;
    let before = device.memory_in_use();
    let buffer = readback_buffer(&device, 64)?;
    let image = image(
        &device,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_SRC,
    )?;
    let living = device.memory_in_use();
    assert_eq!(living.allocations, before.allocations + 2);
    assert!(living.bytes >= before.bytes + 64 + 4 * 4 * 4, "{living:?}");
    drop((buffer, image));
    assert_eq!(device.memory_in_use(), before);
    Ok(())
}
