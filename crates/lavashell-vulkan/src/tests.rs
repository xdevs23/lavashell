// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use ash::vk;
use std::num::TryFromIntError;
use std::sync::Arc;

mod buffer;
mod copy;
mod descriptor;
mod foreign_memory;
mod pipeline;
mod render_pass;
mod render_target;
mod swapchain;

const EXTERNAL: [&std::ffi::CStr; 2] = [
    ash::khr::external_memory_fd::NAME,
    ash::khr::external_semaphore_fd::NAME,
];

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Vulkan(#[from] Error),
    #[error("the machine offers no Vulkan physical device")]
    NoPhysicalDevice,
    #[error("the physical device has no graphics queue family")]
    NoGraphicsQueueFamily,
    #[error("the index of the graphics queue family does not fit 32 bits")]
    QueueFamilyIndex(#[source] TryFromIntError),
    #[error(transparent)]
    Buffer(#[from] BufferError),
    #[error("the size of a test buffer is zero")]
    BufferSize(#[source] TryFromIntError),
    #[error(transparent)]
    View(#[from] ViewError),
    #[error(transparent)]
    Shader(#[from] ShaderError),
    #[error(transparent)]
    Descriptor(#[from] DescriptorError),
    #[error("the push constant size of a test is zero")]
    PushConstantSize(#[source] TryFromIntError),
    #[error("the test shader is not WGSL")]
    ParseShader(#[source] naga::front::wgsl::ParseError),
    #[error("the operation succeeded where the test expects a refusal")]
    Accepted,
    #[error("an extent of a test is zero")]
    Extent(#[source] TryFromIntError),
    #[error("the headless surface offers no format")]
    NoSurfaceFormat,
    #[error("the headless swapchain does not offer an image")]
    NoSwapchainImage,
    #[error("the number of memory heaps does not fit the size of a list")]
    HeapCount(#[source] TryFromIntError),
}

fn device() -> Result<Arc<Device>, TestError> {
    device_with(&EXTERNAL)
}

fn device_with(extensions: &[&'static std::ffi::CStr]) -> Result<Arc<Device>, TestError> {
    let instance = instance()?;
    let (physical, queue_family) = graphics_device(&instance)?;
    let device = Device::create(
        physical,
        &DeviceRequest {
            queue_family,
            extensions,
            features: Features::default(),
        },
    )?;
    Ok(device)
}

fn instance() -> Result<Arc<Instance>, TestError> {
    Ok(Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[],
    })?)
}

fn graphics_device(instance: &Arc<Instance>) -> Result<(PhysicalDevice<'_>, u32), TestError> {
    let physical = instance
        .physical_devices()?
        .into_iter()
        .next()
        .ok_or(TestError::NoPhysicalDevice)?;
    let family = (physical.queue_families().iter())
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or(TestError::NoGraphicsQueueFamily)?;
    let family = u32::try_from(family).map_err(TestError::QueueFamilyIndex)?;
    Ok((physical, family))
}

fn description() -> ImageDescription {
    ImageDescription {
        format: vk::Format::R8G8B8A8_SRGB,
        extent: vk::Extent2D {
            width: 8,
            height: 8,
        },
        usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
    }
}

#[test]
fn a_physical_device_describes_itself() -> Result<(), TestError> {
    let device = device()?;
    let physical = device.physical_device();
    assert_ne!(physical.name()?, "");
    assert!(
        physical
            .extensions()?
            .contains(ash::khr::external_memory_fd::NAME)
    );
    assert_ne!(physical.device_uuid()?, [0; vk::UUID_SIZE]);
    assert!(physical.memory_properties().memory_type_count > 0);
    Ok(())
}

#[test]
fn a_physical_device_names_the_driver_that_runs_it() -> Result<(), TestError> {
    let device = device()?;
    assert_ne!(
        device.physical_device().driver_id()?,
        vk::DriverId::default()
    );
    Ok(())
}

#[test]
fn an_instance_finds_a_physical_device_by_its_driver_and_lists_the_drivers_it_found_otherwise()
-> Result<(), TestError> {
    let instance = instance()?;
    let (physical, _family) = graphics_device(&instance)?;
    let driver = physical.driver_id()?;
    let found = instance.physical_device_with_driver(driver)?;
    assert_eq!(found.driver_id()?, driver);
    let unknown = vk::DriverId::from_raw(i32::MAX);
    assert!(matches!(
        instance.physical_device_with_driver(unknown),
        Err(Error::MissingDriver { wanted, found }) if wanted == unknown && found.contains(&driver)
    ));
    Ok(())
}

#[test]
fn a_device_without_a_requested_extension_is_refused() {
    let created = device_with(&[c"VK_LAVASHELL_absent"]);
    assert!(matches!(
        created,
        Err(TestError::Vulkan(Error::MissingExtension(name))) if name == c"VK_LAVASHELL_absent"
    ));
}

#[test]
fn a_device_enables_the_requested_features_that_the_physical_device_supports()
-> Result<(), TestError> {
    let instance = instance()?;
    let (physical, queue_family) = graphics_device(&instance)?;
    let offered = physical.features()?;
    let without_ycbcr = offered.without(DeviceFeature::SamplerYcbcrConversion);
    let mut requests = DeviceFeatureRequests::default();
    requests.request(RequestableFeature::DualSourceBlending);
    requests.request(RequestableFeature::SamplerYcbcrConversion);
    let device = Device::create(
        physical,
        &DeviceRequest {
            queue_family,
            extensions: &[],
            features: requests.supported_by(without_ycbcr),
        },
    )?;
    let dual_source = Features::new([DeviceFeature::DualSourceBlending]);
    assert_eq!(device.features(), dual_source.intersection(offered));
    Ok(())
}

fn released_red(exportable: ExportableImage) -> Result<ExternalRelease, TestError> {
    let image = exportable.image().clone();
    let mut recording = Commands::new(image.device())?.record()?;
    recording.discard(&image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    let red = vk::ClearColorValue {
        float32: [1.0, 0.0, 0.0, 1.0],
    };
    recording.clear(&image, red)?;
    let (release, commands) = exportable.release(recording)?.finish()?;
    assert!(Arc::ptr_eq(commands.device(), image.device()));
    Ok(release)
}

#[test]
fn a_cleared_image_is_released_imported_by_another_device_and_returned() -> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let exportable = Image::exportable(&producer, &description())?;
    let release = released_red(exportable)?;
    assert_eq!(release.description(), description());
    let imported = ImportedImage::new(&consumer, &release)?;
    let mut recording = Commands::new(&consumer)?.record()?;
    let held = recording.acquire(&imported, release)?;
    let sampled = ImageState::new(
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        QueueFamily::Device,
    );
    recording.transition(held.image(), sampled)?;
    let (returned, commands) = held.release(recording)?.finish()?;
    assert!(Arc::ptr_eq(commands.device(), &consumer));
    let mut recording = Commands::new(&producer)?.record()?;
    let exportable = recording.reacquire(returned)?;
    recording.transition(exportable.image(), sampled)?;
    let commands = recording.finish()?.submit()?.reclaim()?;
    assert!(Arc::ptr_eq(commands.device(), &producer));
    released_red(exportable).map(drop)
}

#[test]
fn a_released_image_is_not_recorded_on_until_it_returns() -> Result<(), TestError> {
    let producer = device()?;
    let exportable = Image::exportable(&producer, &description())?;
    let image = exportable.image().clone();
    let release = released_red(exportable)?;
    let mut recording = Commands::new(&producer)?.record()?;
    assert!(matches!(
        recording.discard(&image, vk::ImageLayout::GENERAL),
        Err(Error::ReleasedImage)
    ));
    let _returned_to_the_producer = recording.reacquire(release)?;
    recording.discard(&image, vk::ImageLayout::GENERAL)?;
    Ok(())
}

#[test]
fn an_imported_image_is_not_recorded_on_before_its_release_is_acquired() -> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let release = released_red(Image::exportable(&producer, &description())?)?;
    let imported = ImportedImage::new(&consumer, &release)?;
    let mut recording = Commands::new(&consumer)?.record()?;
    assert!(matches!(
        recording.discard(imported.image(), vk::ImageLayout::GENERAL),
        Err(Error::ReleasedImage)
    ));
    let held = recording.acquire(&imported, release)?;
    recording.discard(held.image(), vk::ImageLayout::GENERAL)?;
    Ok(())
}

#[test]
fn a_release_of_another_image_is_not_acquired() -> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let released = || released_red(Image::exportable(&producer, &description())?);
    let imported = ImportedImage::new(&consumer, &released()?)?;
    let mut recording = Commands::new(&consumer)?.record()?;
    assert!(matches!(
        recording.acquire(&imported, released()?),
        Err(Error::ForeignRelease)
    ));
    Ok(())
}

#[test]
fn a_recording_refuses_images_it_knows_nothing_about() -> Result<(), TestError> {
    let device = device()?;
    let other = self::device()?;
    let image = Image::new(&device, &description())?;
    let mut recording = Commands::new(&device)?.record()?;
    let sampled = ImageState::new(
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        QueueFamily::Device,
    );
    assert!(matches!(
        recording.transition(&image, sampled),
        Err(Error::UnknownImageState)
    ));
    let foreign = Image::new(&other, &description())?;
    assert!(matches!(
        recording.discard(&foreign, vk::ImageLayout::GENERAL),
        Err(Error::ForeignObject)
    ));
    Ok(())
}

#[test]
fn a_timer_reads_the_time_between_its_timestamps() -> Result<(), TestError> {
    let device = device()?;
    let timer = GpuTimer::new(&device)?.start()?.stop()?;
    device.signal()?.wait()?;
    assert!(matches!(timer.reading()?, Reading::Elapsed(_)));
    let timer = timer.reset()?.start()?.stop()?;
    device.signal()?.wait()?;
    assert!(matches!(timer.reading()?, Reading::Elapsed(_)));
    Ok(())
}

#[test]
fn a_signal_completes_after_the_work_before_it() -> Result<(), TestError> {
    let device = device()?;
    let signal = device.signal()?;
    signal.wait()?;
    assert_eq!(signal.status()?, Status::Complete);
    let exported = device.signal_sync_fd()?;
    exported.submission.wait()?;
    assert_eq!(exported.submission.status()?, Status::Complete);
    Ok(())
}

#[test]
fn a_device_reports_a_budget_per_heap_only_with_the_budget_extension() -> Result<(), TestError> {
    let device = device()?;
    let physical = device.physical_device();
    let offered = physical
        .extensions()?
        .contains(ash::ext::memory_budget::NAME);
    let heap_count = usize::try_from(physical.memory_properties().memory_heap_count)
        .map_err(TestError::HeapCount)?;
    let budget = physical.memory_budget()?;
    assert_eq!(
        budget.map(|heaps| heaps.len()),
        offered.then_some(heap_count)
    );
    Ok(())
}

#[test]
fn a_debug_messenger_records_every_error_message_of_its_instance() -> Result<(), TestError> {
    let instance = Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[ash::ext::debug_utils::NAME],
    })?;
    let messenger = DebugMessenger::new(&instance)?;
    assert_eq!(messenger.errors(), Vec::<String>::new());
    let utils = ash::ext::debug_utils::Instance::new(instance.entry(), instance.ash());
    let data = vk::DebugUtilsMessengerCallbackDataEXT::default().message(c"a planted error");
    // SAFETY: ash 0.38 offers vkSubmitDebugUtilsMessageEXT only as an unsafe function. The instance enabled
    // `VK_EXT_debug_utils`, and the callback data with its message exists through the call.
    unsafe {
        utils.submit_debug_utils_message(
            vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION,
            &data,
        );
    }
    assert_eq!(messenger.errors(), vec!["a planted error".to_owned()]);
    Ok(())
}
