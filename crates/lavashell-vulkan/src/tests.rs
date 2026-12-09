// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use ash::vk;
use lavashell_enum_values::FlagSet;
use lavashell_test_ash::{DebugMessenger, SoleDeviceError, SpirvValError};
use std::ffi::CStr;
use std::num::{NonZeroU32, TryFromIntError};
use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError};

mod buffer;
mod converted_view;
mod copy;
mod descriptor;
mod dma_buf;
mod foreign_memory;
mod host_readback;
mod image_support;
mod pipeline;
mod read_bounds;
mod render_pass;
mod render_target;
mod resident_image;
mod robust_buffer_access;
mod swapchain;

const EXTERNAL: [&std::ffi::CStr; 2] = [
    ash::khr::external_memory_fd::NAME,
    ash::khr::external_semaphore_fd::NAME,
];

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Vulkan(#[from] Error),
    #[error(transparent)]
    DmaBuf(#[from] DmaBufError),
    #[error(transparent)]
    SoleDevice(#[from] SoleDeviceError),
    #[error("the Vulkan driver cannot create a debug messenger")]
    CreateMessenger(#[source] vk::Result),
    #[error(transparent)]
    Buffer(#[from] BufferError),
    #[error("the size of a test buffer is zero")]
    BufferSize(#[source] TryFromIntError),
    #[error("the byte length of test buffer contents does not fit a buffer size")]
    ContentsLength(#[source] TryFromIntError),
    #[error(transparent)]
    View(#[from] ViewError),
    #[error(transparent)]
    Shader(#[from] ShaderError),
    #[error(transparent)]
    SpirvVal(#[from] SpirvValError),
    #[error(transparent)]
    Descriptor(#[from] DescriptorError),
    #[error("the set count of a test pool is zero or beyond 32 bits")]
    PoolCapacity(#[source] TryFromIntError),
    #[error("the push constant size of a test is zero")]
    PushConstantSize(#[source] TryFromIntError),
    #[error("the test shader is not WGSL")]
    ParseShader(#[source] naga::front::wgsl::ParseError),
    #[error("the words of a test shader do not parse as SPIR-V")]
    ReadSpirv(#[source] rspirv::binary::ParseState),
    #[error(transparent)]
    SizeQueries(#[from] lavashell_test_ash::UnreadableSpirv),
    #[error("the operation succeeded where the test expects a refusal")]
    Accepted,
    #[error("the lender took back {0} releases where the test expects one")]
    TakenBack(usize),
    #[error("the host readback of a test failed at {step:?}")]
    HostReadback {
        step: host_readback::HostReadbackStep,
        #[source]
        source: vk::Result,
    },
    #[error("the test device has no host-visible coherent memory for a host readback")]
    NoHostReadableMemory,
    #[error("an offset of a test does not fit a signed image offset")]
    Offset(#[source] TryFromIntError),
    #[error("an extent of a test is zero")]
    Extent(#[source] TryFromIntError),
    #[error("the headless surface offers no format")]
    NoSurfaceFormat,
    #[error("the headless swapchain does not offer an image")]
    NoSwapchainImage,
    #[error("the number of memory heaps does not fit the size of a list")]
    HeapCount(#[source] TryFromIntError),
}

struct InstanceMessages {
    messenger: DebugMessenger,
    _instance: Arc<Instance>,
}

impl InstanceMessages {
    fn of(instance: &Arc<Instance>) -> Result<Self, TestError> {
        instance.require(&[ash::ext::debug_utils::NAME])?;
        // SAFETY: The instance enabled `VK_EXT_debug_utils`, as the check above shows. The `Arc` of the instance is
        // declared after the messenger, so it keeps the instance alive until the messenger is destroyed.
        let messenger = unsafe { DebugMessenger::new(instance.entry(), instance.ash()) }
            .map_err(TestError::CreateMessenger)?;
        Ok(Self {
            messenger,
            _instance: Arc::clone(instance),
        })
    }

    fn errors(&self) -> Vec<String> {
        self.messenger.errors()
    }
}

pub(crate) fn sole_graphics_device(
    instance: &Arc<Instance>,
) -> Result<(PhysicalDevice<'_>, u32), SoleDeviceError> {
    // SAFETY: The instance is live as long as its `Arc`.
    let (handle, family) = unsafe { lavashell_test_ash::sole_graphics_device(instance.ash()) }?;
    Ok((PhysicalDevice::new(instance, handle), family))
}

fn validate_with_spirv_val(shader: &ValidatedShaderWords) -> Result<(), SpirvValError> {
    lavashell_test_ash::validate_spirv_words(shader.words())
}

struct RequireNoReportedErrors(InstanceMessages);

impl Drop for RequireNoReportedErrors {
    fn drop(&mut self) {
        let errors = self.0.errors();
        assert!(
            errors.is_empty() || std::thread::panicking(),
            "Vulkan reported errors: {errors:?}"
        );
    }
}

struct ValidatedDevice {
    device: Arc<Device>,
    _errors: RequireNoReportedErrors,
}

impl Deref for ValidatedDevice {
    type Target = Arc<Device>;

    fn deref(&self) -> &Arc<Device> {
        &self.device
    }
}

fn validated_instance(
    api_version: u32,
    extensions: &[&'static CStr],
) -> Result<(Arc<Instance>, RequireNoReportedErrors), TestError> {
    let extensions: Vec<_> = (extensions.iter().copied())
        .chain([ash::ext::debug_utils::NAME])
        .collect();
    let instance = Instance::create(&InstanceRequest {
        api_version,
        extensions: &extensions,
    })?;
    let messages = InstanceMessages::of(&instance)?;
    Ok((instance, RequireNoReportedErrors(messages)))
}

fn validated_device(
    create: impl FnOnce(PhysicalDevice<'_>, u32) -> Result<Arc<Device>, Error>,
) -> Result<ValidatedDevice, TestError> {
    validated_device_through(vk::API_VERSION_1_2, create)
}

fn validated_device_through(
    api_version: u32,
    create: impl FnOnce(PhysicalDevice<'_>, u32) -> Result<Arc<Device>, Error>,
) -> Result<ValidatedDevice, TestError> {
    let (instance, errors) = validated_instance(api_version, &[])?;
    let (physical, queue_family) = sole_graphics_device(&instance)?;
    Ok(ValidatedDevice {
        device: create(physical, queue_family)?,
        _errors: errors,
    })
}

fn device() -> Result<ValidatedDevice, TestError> {
    device_with(
        &EXTERNAL,
        Features::new([DeviceFeature::RobustBufferAccess]),
    )
}

fn device_with(
    extensions: &[&'static CStr],
    features: Features,
) -> Result<ValidatedDevice, TestError> {
    validated_device(|physical, queue_family| {
        Device::create(
            physical,
            &DeviceRequest {
                queue_family,
                extensions,
                features,
            },
        )
    })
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
fn a_device_without_a_requested_extension_is_refused() {
    let created = device_with(&[c"VK_LAVASHELL_absent"], Features::default());
    assert!(matches!(
        created,
        Err(TestError::Vulkan(Error::MissingExtension(name))) if name == c"VK_LAVASHELL_absent"
    ));
}

#[test]
fn a_device_enables_the_requested_features_that_the_physical_device_supports()
-> Result<(), TestError> {
    let device = validated_device(|physical, queue_family| {
        let without_ycbcr = physical
            .features()
            .without(DeviceFeature::SamplerYcbcrConversion);
        let mut requests = DeviceFeatureRequests::default();
        requests.request(RequestableFeature::DualSourceBlending);
        requests.request(RequestableFeature::SamplerYcbcrConversion);
        requests.request(RequestableFeature::RobustBufferAccess);
        Device::create(
            physical,
            &DeviceRequest {
                queue_family,
                extensions: &[],
                features: requests.supported_by(without_ycbcr),
            },
        )
    })?;
    let offered = device.physical_device().features();
    let enabled = Features::new([
        DeviceFeature::DualSourceBlending,
        DeviceFeature::RobustBufferAccess,
    ]);
    assert_eq!(device.features(), enabled.intersection(offered));
    Ok(())
}

fn released_red(
    producer: &Arc<Device>,
    exportable: ExportableImage,
) -> Result<ExternalRelease, TestError> {
    let mut recording = Commands::new(producer)?.record()?;
    recording.discard(&exportable, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    let red = vk::ClearColorValue {
        float32: [1.0, 0.0, 0.0, 1.0],
    };
    recording.clear(&exportable, red)?;
    let (release, commands) = exportable.release(recording)?.finish()?;
    assert!(Arc::ptr_eq(commands.device(), producer));
    Ok(release)
}

#[derive(Default)]
struct TakenBack(Mutex<Vec<ExternalRelease>>);

impl ReleaseLender for TakenBack {
    fn take_back(&self, release: ExternalRelease) {
        (self.0.lock().unwrap_or_else(PoisonError::into_inner)).push(release);
    }
}

impl TakenBack {
    fn only_release(&self) -> Result<ExternalRelease, TestError> {
        let mut taken = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        match (taken.pop(), taken.len()) {
            (Some(release), 0) => Ok(release),
            (last, earlier) => Err(TestError::TakenBack(earlier + usize::from(last.is_some()))),
        }
    }
}

fn lent(release: ExternalRelease, lender: &Arc<TakenBack>) -> LentRelease {
    let lender: Arc<dyn ReleaseLender> = lender.clone();
    LentRelease::new(release, lender)
}

#[test]
fn a_lent_release_dropped_before_it_is_acquired_goes_back_to_its_lender_once()
-> Result<(), TestError> {
    let producer = device()?;
    let lender = Arc::new(TakenBack::default());
    let release = released_red(&producer, Image::exportable(&producer, &description())?)?;
    drop(lent(release, &lender));
    let mut recording = Commands::new(&producer)?.record()?;
    let exportable = recording.reacquire(lender.only_release()?)?;
    drop(recording.finish()?.submit()?.reclaim()?);
    released_red(&producer, exportable).map(drop)
}

#[test]
fn an_opaque_fd_exported_under_another_driver_of_the_same_device_is_refused_on_import()
-> Result<(), TestError> {
    let device = device()?;
    let export = Image::exportable(&device, &description())?.export()?;
    let other_driver = DeviceIdentity {
        driver_uuid: export.exporter().driver_uuid.map(|byte| !byte),
        ..export.exporter()
    };
    let from_other_driver = OpaqueFdExport::new(
        export
            .fd()
            .try_clone()
            .map_err(Error::DuplicateDescriptor)?,
        export.description(),
        export.allocation(),
        other_driver,
    );
    let refused = Image::import(&device, &from_other_driver);
    assert!(matches!(
        refused,
        Err(Error::ForeignFromAnotherDevice { exporter, importer })
            if *exporter == other_driver && *importer == export.exporter()
    ));
    Image::import(&device, &export).map(drop)?;
    Ok(())
}

#[test]
fn a_cleared_image_is_released_imported_by_another_device_and_returned() -> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let exportable = Image::exportable(&producer, &description())?;
    let release = released_red(&producer, exportable)?;
    assert_eq!(release.description(), description());
    let imported = ImportedImage::new(&consumer, &release)?;
    let mut recording = Commands::new(&consumer)?.record()?;
    let lender = Arc::new(TakenBack::default());
    let held = recording.acquire(&imported, lent(release, &lender), vk::ImageLayout::GENERAL)?;
    let sampled = ImageState::new(
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        QueueFamily::Device,
    );
    recording.transition(&held, sampled)?;
    let commands = (held.release(recording))
        .map_err(|(_unreleased_image, error)| error)?
        .finish()?;
    assert!(Arc::ptr_eq(commands.device(), &consumer));
    let mut recording = Commands::new(&producer)?.record()?;
    let exportable = recording.reacquire(lender.only_release()?)?;
    recording.transition(&exportable, sampled)?;
    let commands = recording.finish()?.submit()?.reclaim()?;
    assert!(Arc::ptr_eq(commands.device(), &producer));
    released_red(&producer, exportable).map(drop)
}

#[test]
fn a_held_image_is_released_by_a_recording_other_than_the_one_that_acquired_it()
-> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let release = released_red(&producer, Image::exportable(&producer, &description())?)?;
    let imported = ImportedImage::new(&consumer, &release)?;
    let mut acquiring = Commands::new(&consumer)?.record()?;
    let lender = Arc::new(TakenBack::default());
    let held = acquiring.acquire(&imported, lent(release, &lender), vk::ImageLayout::GENERAL)?;
    let acquired = acquiring.finish()?.submit()?.reclaim()?;
    let _released_by_the_consumer = (held.release(acquired.record()?))
        .map_err(|(_unreleased_image, error)| error)?
        .finish()?;
    let mut recording = Commands::new(&producer)?.record()?;
    let exportable = recording.reacquire(lender.only_release()?)?;
    drop(recording.finish()?.submit()?.reclaim()?);
    released_red(&producer, exportable).map(drop)
}

#[test]
fn a_held_image_is_not_released_while_a_copy_of_its_resident_binds_it() -> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let release = released_red(&producer, Image::exportable(&producer, &description())?)?;
    let imported = ImportedImage::new(&consumer, &release)?;
    let mut acquiring = Commands::new(&consumer)?.record()?;
    let lent = lent(release, &Arc::default());
    let held = acquiring.acquire(&imported, lent, vk::ImageLayout::GENERAL)?;
    let acquired = acquiring.finish()?.submit()?.reclaim()?;
    let _bound = Arc::clone(held.resident());
    assert!(matches!(
        held.release(acquired.record()?),
        Err((_, Error::HeldImageBound))
    ));
    Ok(())
}

#[test]
fn a_release_of_another_image_is_not_acquired() -> Result<(), TestError> {
    let producer = device()?;
    let consumer = device()?;
    let released = || released_red(&producer, Image::exportable(&producer, &description())?);
    let imported = ImportedImage::new(&consumer, &released()?)?;
    let mut recording = Commands::new(&consumer)?.record()?;
    assert!(matches!(
        recording.acquire(
            &imported,
            lent(released()?, &Arc::default()),
            vk::ImageLayout::GENERAL
        ),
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

fn timer(device: &Arc<Device>, spans: NonZeroU32) -> Result<Arc<GpuTimer>, TestError> {
    Ok(Arc::new(GpuTimer::new(&device.timestamp_clock()?, spans)?))
}

#[test]
fn a_timer_reads_the_time_of_each_span_its_recording_stamped_again_after_a_reset()
-> Result<(), TestError> {
    let device = device()?;
    let timer = timer(&device, NonZeroU32::MIN.saturating_add(1))?;
    let mut commands = Commands::new(&device)?;
    for _ in 0..2 {
        let mut recording = commands.record()?;
        recording.reset_timer(&timer)?;
        for span in 0..2 {
            recording.stamp_timer(&timer, span, SpanEdge::Start)?;
            recording.stamp_timer(&timer, span, SpanEdge::End)?;
        }
        let (reclaimed, span_times) = recording.finish()?.submit()?.reclaim_timed(&timer)?;
        assert!(matches!(
            span_times.as_slice(),
            [SpanTime::Elapsed(_), SpanTime::Elapsed(_)]
        ));
        commands = reclaimed;
    }
    Ok(())
}

#[test]
fn a_timer_reads_only_through_a_submission_that_reset_it_and_only_the_spans_it_stamped()
-> Result<(), TestError> {
    let device = device()?;
    let timer = timer(&device, NonZeroU32::MIN.saturating_add(1))?;
    let untimed = Commands::new(&device)?.record()?.finish()?.submit()?;
    assert!(matches!(
        untimed.reclaim_timed(&timer),
        Err(Error::TimerNotReset)
    ));
    let mut recording = Commands::new(&device)?.record()?;
    recording.reset_timer(&timer)?;
    recording.stamp_timer(&timer, 0, SpanEdge::Start)?;
    recording.stamp_timer(&timer, 0, SpanEdge::End)?;
    recording.stamp_timer(&timer, 1, SpanEdge::Start)?;
    let (_commands, span_times) = recording.finish()?.submit()?.reclaim_timed(&timer)?;
    assert!(matches!(
        span_times.as_slice(),
        [SpanTime::Elapsed(_), SpanTime::Unstamped]
    ));
    Ok(())
}

#[test]
fn a_recording_stamps_only_the_spans_of_a_timer_it_reset_and_each_edge_once()
-> Result<(), TestError> {
    let device = device()?;
    let timer = timer(&device, NonZeroU32::MIN)?;
    let mut recording = Commands::new(&device)?.record()?;
    assert!(matches!(
        recording.stamp_timer(&timer, 0, SpanEdge::Start),
        Err(Error::TimerNotReset)
    ));
    recording.reset_timer(&timer)?;
    assert!(matches!(
        recording.stamp_timer(&timer, 1, SpanEdge::Start),
        Err(Error::TimerSpan { span: 1, .. })
    ));
    recording.stamp_timer(&timer, 0, SpanEdge::Start)?;
    assert!(matches!(
        recording.stamp_timer(&timer, 0, SpanEdge::Start),
        Err(Error::TimerStampedTwice {
            span: 0,
            edge: SpanEdge::Start
        })
    ));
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
    let messages = InstanceMessages::of(&instance)?;
    assert_eq!(messages.errors(), Vec::<String>::new());
    plant_error(&instance)?;
    assert_eq!(messages.errors(), vec!["a planted error".to_owned()]);
    Ok(())
}

fn plant_error(instance: &Instance) -> Result<(), TestError> {
    instance.require(&[ash::ext::debug_utils::NAME])?;
    let utils = ash::ext::debug_utils::Instance::new(instance.entry(), instance.ash());
    let data = vk::DebugUtilsMessengerCallbackDataEXT::default().message(c"a planted error");
    // SAFETY: ash 0.38 offers vkSubmitDebugUtilsMessageEXT only as an unsafe function. The instance enabled
    // `VK_EXT_debug_utils`, as the check above shows, and the callback data with its message exists through the call.
    unsafe {
        utils.submit_debug_utils_message(
            vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION,
            &data,
        );
    }
    Ok(())
}

#[test]
fn a_validated_device_fails_the_test_once_its_instance_reported_an_error() -> Result<(), TestError>
{
    let device = device()?;
    plant_error(device.instance())?;
    let dropped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(device)));
    assert!(dropped.is_err());
    Ok(())
}
