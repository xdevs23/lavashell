// SPDX-License-Identifier: GPL-3.0-only
use super::buffer::host_buffer;
use super::copy::whole;
use super::*;
use lavashell_enum_values::FlagSet;

const RESTING: vk::ImageLayout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;

fn resident(device: &Arc<Device>) -> Result<ResidentImage, TestError> {
    let description = ImageDescription {
        format: vk::Format::R8_UNORM,
        extent: vk::Extent2D {
            width: 4,
            height: 4,
        },
        usage: vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST,
    };
    Ok(ResidentImage::new(device, &description, RESTING)?)
}

#[test]
fn a_resident_image_keeps_the_texels_of_one_submission_for_the_next() -> Result<(), TestError> {
    let device = device()?;
    let image = resident(&device)?;
    let uploaded = (0..16).collect::<Vec<u8>>();
    let uses = BufferUses::new([BufferUse::TransferSource]);
    let upload = host_buffer(&device, 16, uses, BufferMemoryKind::HostUpload)?;
    upload.write(0, &uploaded)?;
    let mut writing = Commands::new(&device)?.record()?;
    writing.track_resident(&image)?;
    writing.copy_buffer_to_image(&upload, image.image(), whole()?)?;
    let written = writing.finish()?;
    assert_eq!(
        written.final_state(image.image()),
        Some(ImageState::new(RESTING, QueueFamily::Device))
    );
    let commands = written.submit()?.reclaim()?;
    let uses = BufferUses::new([BufferUse::TransferDestination]);
    let readback = host_buffer(&device, 16, uses, BufferMemoryKind::HostReadback)?;
    let mut reading = commands.record()?;
    reading.track_resident(&image)?;
    reading.track_resident(&image)?;
    reading.copy_image_to_buffer(image.image(), &readback, whole()?)?;
    let _commands: Commands = reading.finish()?.submit()?.reclaim()?;
    assert_eq!(readback.read(0, 16)?, uploaded);
    Ok(())
}

fn cleared_resident(
    device: &Arc<Device>,
    usage: vk::ImageUsageFlags,
) -> Result<ResidentImage, Error> {
    let description = ImageDescription {
        format: vk::Format::R8_UNORM,
        extent: vk::Extent2D {
            width: 4,
            height: 4,
        },
        usage,
    };
    let white = vk::ClearColorValue {
        float32: [1.0, 1.0, 1.0, 1.0],
    };
    ResidentImage::cleared(device, &description, RESTING, white)
}

const TRANSFERS: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::TRANSFER_SRC.as_raw() | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

fn read_resident(
    commands: Commands,
    image: &ResidentImage,
) -> Result<(Commands, Vec<u8>), TestError> {
    let device = Arc::clone(commands.device());
    let uses = BufferUses::new([BufferUse::TransferDestination]);
    let readback = host_buffer(&device, 16, uses, BufferMemoryKind::HostReadback)?;
    let mut reading = commands.record()?;
    reading.track_resident(image)?;
    reading.copy_image_to_buffer(image.image(), &readback, whole()?)?;
    let commands = reading.finish()?.submit()?.reclaim()?;
    Ok((commands, readback.read(0, 16)?))
}

#[test]
fn a_cleared_resident_image_is_cleared_before_its_first_use_and_never_again()
-> Result<(), TestError> {
    let device = device()?;
    let image = cleared_resident(&device, TRANSFERS)?;
    let mut unsubmitted = Commands::new(&device)?.record()?;
    unsubmitted.track_resident(&image)?;
    drop(unsubmitted.finish()?);
    let (commands, first) = read_resident(Commands::new(&device)?, &image)?;
    assert_eq!(first, [255; 16]);
    let written = (0..16).collect::<Vec<u8>>();
    let uses = BufferUses::new([BufferUse::TransferSource]);
    let upload = host_buffer(&device, 16, uses, BufferMemoryKind::HostUpload)?;
    upload.write(0, &written)?;
    let mut writing = commands.record()?;
    writing.track_resident(&image)?;
    writing.copy_buffer_to_image(&upload, image.image(), whole()?)?;
    let commands = writing.finish()?.submit()?.reclaim()?;
    let (_commands, kept) = read_resident(commands, &image)?;
    assert_eq!(kept, written);
    Ok(())
}

#[test]
fn a_cleared_resident_image_needs_the_transfer_destination_usage() -> Result<(), TestError> {
    let device = device()?;
    assert!(matches!(
        cleared_resident(&device, vk::ImageUsageFlags::TRANSFER_SRC),
        Err(Error::ImageUsage { required, .. }) if required == vk::ImageUsageFlags::TRANSFER_DST
    ));
    Ok(())
}

const FOREIGN_HANDOVER: [&std::ffi::CStr; 2] = [
    ash::ext::queue_family_foreign::NAME,
    ash::khr::external_semaphore_fd::NAME,
];

#[test]
fn an_image_handed_to_the_foreign_queue_family_is_taken_over_by_the_commands_that_next_read_it_and_handed_back()
-> Result<(), TestError> {
    let device = device_with(&FOREIGN_HANDOVER)?;
    let image = resident(&device)?;
    let resting = ImageState::new(RESTING, QueueFamily::Device);
    let foreign = ImageState::new(vk::ImageLayout::GENERAL, QueueFamily::Foreign);
    let mut handing_over = Commands::new(&device)?.record()?;
    handing_over.hand_back_to_foreign(&image)?;
    let handed_over = handing_over.finish()?;
    assert_eq!(handed_over.final_state(image.image()), Some(foreign));
    let commands = handed_over.submit()?.reclaim()?;
    let mut reading = commands.record()?;
    reading.track_resident(&image)?;
    let read = reading.finish()?;
    assert_eq!(read.final_state(image.image()), Some(resting));
    let mut unsubmitted = Commands::new(&device)?.record()?;
    unsubmitted.track_resident(&image)?;
    unsubmitted.hand_back_to_foreign(&image)?;
    assert_eq!(
        unsubmitted.finish()?.final_state(image.image()),
        Some(foreign)
    );
    let commands = read.submit()?.reclaim()?;
    let mut handing_back = commands.record()?;
    handing_back.hand_back_to_foreign(&image)?;
    let handed_back = handing_back.finish()?;
    assert_eq!(handed_back.final_state(image.image()), Some(foreign));
    let (submitted, _release_fence) = handed_back.submit_signaling_sync_fd()?;
    let commands = submitted.reclaim()?;
    let mut taking_over_again = commands.record()?;
    taking_over_again.track_resident(&image)?;
    let _commands: Commands = taking_over_again.finish()?.submit()?.reclaim()?;
    Ok(())
}

#[test]
fn a_recording_that_assumed_where_a_resident_image_was_is_refused_after_a_submission_moved_it()
-> Result<(), TestError> {
    let device = device_with(&FOREIGN_HANDOVER)?;
    let image = resident(&device)?;
    let mut handing_back = Commands::new(&device)?.record()?;
    handing_back.hand_back_to_foreign(&image)?;
    let mut reading = Commands::new(&device)?.record()?;
    reading.track_resident(&image)?;
    let (handed_back, read) = (handing_back.finish()?, reading.finish()?);
    let _commands: Commands = handed_back.submit()?.reclaim()?;
    assert!(matches!(
        read.submit(),
        Err(Error::ResidentMoved { assumed, found })
            if assumed.layout == vk::ImageLayout::UNDEFINED && found.family == QueueFamily::Foreign
    ));
    Ok(())
}
