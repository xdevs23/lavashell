// SPDX-License-Identifier: GPL-3.0-only
use super::buffer::host_buffer;
use super::copy::{GREEN, RED, clear_value, image, whole};
use super::*;

const TRANSFER: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::TRANSFER_SRC.as_raw() | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

fn cleared(device: &Arc<Device>, color: [u8; 4]) -> Result<(Recording, Arc<Image>), TestError> {
    let image = image(device, vk::Format::R8G8B8A8_UNORM, TRANSFER)?;
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    recording.clear(&image, clear_value(color))?;
    Ok((recording, image))
}

fn read_back_target(target: &mut RenderTarget) -> Result<Vec<u8>, TestError> {
    let device = target.image().device().clone();
    let uses = BufferUses::new([BufferUse::TransferDestination]);
    let buffer = host_buffer(&device, 64, uses, BufferMemoryKind::HostReadback)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_render_target(target)?;
    recording.copy_image_to_buffer(target.image(), &buffer, whole()?)?;
    let _commands: Commands = (recording.finish()?)
        .submit_with_render_target(target)?
        .reclaim()?;
    Ok(buffer.read(0, 64)?)
}

#[test]
fn a_render_target_carries_its_pixels_from_one_submission_into_the_next() -> Result<(), TestError> {
    let device = device()?;
    let (recording, image) = cleared(&device, RED)?;
    let (_created, mut target) =
        (recording.finish()?).submit_as_render_target(&image, vk::ImageLayout::GENERAL)?;
    assert_eq!(read_back_target(&mut target)?, RED.repeat(16));
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_render_target(&target)?;
    recording.clear(target.image(), clear_value(GREEN))?;
    let _drawn = (recording.finish()?).submit_with_render_target(&mut target)?;
    assert_eq!(read_back_target(&mut target)?, GREEN.repeat(16));
    Ok(())
}

#[test]
fn a_render_target_is_not_made_from_a_recording_that_leaves_its_image_elsewhere()
-> Result<(), TestError> {
    let device = device()?;
    let (mut recording, image) = cleared(&device, RED)?;
    let sampled = ImageState::new(
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        QueueFamily::Device,
    );
    recording.transition(&image, sampled)?;
    let made = (recording.finish()?).submit_as_render_target(&image, vk::ImageLayout::GENERAL);
    assert!(matches!(
        made,
        Err(Error::NotResting { state, .. }) if state == sampled
    ));
    Ok(())
}

#[test]
fn a_recording_that_tracked_a_render_target_runs_only_with_that_target() -> Result<(), TestError> {
    let device = device()?;
    let (recording, image) = cleared(&device, RED)?;
    let (_created, target) =
        (recording.finish()?).submit_as_render_target(&image, vk::ImageLayout::GENERAL)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_render_target(&target)?;
    assert!(matches!(
        recording.finish()?.submit(),
        Err(Error::RenderTargetNotSubmitted)
    ));
    let (recording, image) = cleared(&device, GREEN)?;
    let (_created, mut other) =
        (recording.finish()?).submit_as_render_target(&image, vk::ImageLayout::GENERAL)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_render_target(&target)?;
    assert!(matches!(
        recording.finish()?.submit_with_render_target(&mut other),
        Err(Error::RenderTargetNotTracked)
    ));
    Ok(())
}

#[test]
fn a_recording_tracks_a_render_target_once() -> Result<(), TestError> {
    let device = device()?;
    let (recording, image) = cleared(&device, RED)?;
    let (_created, target) =
        (recording.finish()?).submit_as_render_target(&image, vk::ImageLayout::GENERAL)?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_render_target(&target)?;
    assert!(matches!(
        recording.track_render_target(&target),
        Err(Error::SecondRenderTarget)
    ));
    Ok(())
}

#[test]
fn a_held_image_becomes_a_render_target_that_rests_in_the_external_queue_family()
-> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let description = ImageDescription {
        format: vk::Format::R8G8B8A8_UNORM,
        extent: vk::Extent2D {
            width: 4,
            height: 4,
        },
        usage: TRANSFER,
    };
    let exportable = Image::exportable(&producer, &description)?;
    let mut recording = Commands::new(&producer)?.record()?;
    recording.discard(exportable.image(), vk::ImageLayout::GENERAL)?;
    let (release, _commands) = exportable.release(recording)?.finish()?;
    let imported = ImportedImage::new(&consumer, &release)?;
    let mut recording = Commands::new(&consumer)?.record()?;
    let held = recording.acquire(&imported, release)?;
    recording.clear(held.image(), clear_value(GREEN))?;
    let (_created, mut target) = held.submit_as_render_target(recording)?;
    assert!(target.image().is_released());
    assert_eq!(read_back_target(&mut target)?, GREEN.repeat(16));
    assert!(target.image().is_released());
    Ok(())
}
