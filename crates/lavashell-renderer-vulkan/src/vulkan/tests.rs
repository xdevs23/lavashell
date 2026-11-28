// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use ash::vk::Handle;
use lavashell_core::scene::tree::SceneTree;
use lavashell_core::surface::SurfaceId;
use lavashell_effect_quality::{DrawId, DrawTimeKey, EffectId, VariantId};
use lavashell_renderer::test_scenes::paint_scene_image;
use lavashell_renderer::test_surfaces::{EFFECT_SURFACE, TestSurface, encoded_pixels};
use lavashell_renderer::{
    Collected, CompletionStatus, Fonts, GpuSampleTimer, SampleKind, SampleTag,
};
use lavashell_vulkan::{
    Commands, DeviceFeatureRequests, ExportableImage, ExternalRelease, HostImage, Image,
    ImageDescription, ImageState, PhysicalDevice, Presentation, QueueFamily, Recording,
    RequestableFeature, Semaphore,
};
use skia_safe::ColorType;
use skia_safe::gpu::{SurfaceOrigin, vk as skvk};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const SURFACE: TestSurface = TestSurface::new(8, 8);

const DRAW: DrawTimeKey = DrawTimeKey {
    draw: DrawId {
        surface: SurfaceId::numbered(0),
        leaf: SceneTree::LEAF,
        ordinal: 0,
        effect: EffectId(42),
    },
    variant: VariantId(1),
};

const USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::SAMPLED.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

pub(super) fn description(format: vk::Format) -> ImageDescription {
    let PixelSize { width, height } = SURFACE.pixel_size();
    ImageDescription {
        format,
        extent: vk::Extent2D { width, height },
        usage: USAGE,
    }
}

#[derive(Default)]
pub(super) struct TestLease(Mutex<Option<ExternalRelease>>);

impl SceneLease for TestLease {
    fn hand_back(&self, release: ExternalRelease) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(release);
    }
}

impl TestLease {
    pub fn handed_back(&self) -> Option<ExternalRelease> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    pub fn returned(&self, producer: &Arc<Device>) -> Result<ExportableImage, TestError> {
        let release = (self.handed_back()).ok_or(TestError::Missing("handed back scene image"))?;
        let mut recording = Commands::new(producer)?.record()?;
        let image = recording.reacquire(release)?;
        drop(recording.finish()?.submit()?.reclaim()?);
        Ok(image)
    }
}

pub(super) fn cleared_red(image: &Arc<Image>) -> Result<Recording, TestError> {
    let mut recording = Commands::new(image.device())?.record()?;
    recording.discard(image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    let red = vk::ClearColorValue {
        float32: [1.0, 0.0, 0.0, 1.0],
    };
    recording.clear(image, red)?;
    Ok(recording)
}

const RED: [u8; 4] = [255, 0, 0, 255];

const GREEN: [u8; 4] = [0, 255, 0, 255];

fn fill(canvas: &Canvas, color: [u8; 4]) -> Result<(), TestError> {
    let size = canvas.base_layer_size();
    let info = skia_safe::ImageInfo::new(
        size,
        ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        skia_safe::ColorSpace::new_srgb(),
    );
    let pixels = color.repeat(usize::try_from(size.width * size.height)?);
    assert!(canvas.write_pixels(&info, &pixels, info.min_row_bytes(), (0, 0)));
    Ok(())
}

pub(super) fn assert_red(png: &[u8]) -> Result<(), TestError> {
    let pixels = encoded_pixels(png, skia_safe::AlphaType::Unpremul)?;
    assert_eq!(u64::try_from(pixels.iter().len())?, SURFACE.pixel_count());
    assert_eq!(pixels.iter().find(|pixel| **pixel != RED), None);
    Ok(())
}

#[test]
fn timestamps_poll_unfinished_tokens_and_reclaim_only_completed_slots() -> Result<(), TestError> {
    let mut gpu = VulkanRenderer::headless()?;
    let mut profiler = gpu.create_profiler()?;
    let token = profiler.begin(SampleTag {
        kind: SampleKind::Effect(DRAW),
        ..SampleTag::frame(SurfaceId::numbered(0), 1)
    })?;
    let pending = profiler.collect();
    assert!(pending.samples.is_empty() && pending.failures.is_empty());
    let mut surface = gpu.offscreen(EFFECT_SURFACE.pixel_size())?;
    fill(surface.canvas(), GREEN)?;
    gpu.context
        .flush_and_submit_surface(&mut surface, Some(SyncCpu::No));
    profiler.end(token)?;
    gpu.context.device().wait_idle()?;
    let Collected { samples, failures } = profiler.collect();
    assert!(failures.is_empty());
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].tag.kind, SampleKind::Effect(DRAW));
    assert!(samples[0].elapsed > Duration::ZERO);
    assert!(profiler.collect().samples.is_empty());
    Ok(())
}

#[test]
fn shutdown_retires_three_unpolled_scene_submissions_inside_context_scope() -> Result<(), TestError>
{
    let mut gpu = VulkanRenderer::headless()?;
    let mut mailbox = SceneMailbox::new(3);
    for generation in 1..=3 {
        let mut surface = gpu.offscreen(EFFECT_SURFACE.pixel_size())?;
        fill(surface.canvas(), GREEN)?;
        let pending = gpu.submit_scene(&mut surface, generation, Duration::ZERO)?;
        assert!(mailbox.publish(pending.scene, pending.completion).is_ok());
    }
    assert_eq!(mailbox.pending(), 3);
    assert!(mailbox.latest().is_none());
    drop(mailbox);
    let mut surface = gpu.offscreen(SURFACE.pixel_size())?;
    fill(surface.canvas(), RED)?;
    assert_red(&gpu.png(&mut surface)?)
}

#[test]
fn an_offscreen_surface_outlives_its_renderer() -> Result<(), TestError> {
    let mut gpu = VulkanRenderer::headless()?;
    let mut surface = gpu.offscreen(SURFACE.pixel_size())?;
    fill(surface.canvas(), RED)?;
    drop(gpu);
    drop(surface);
    Ok(())
}

const HOST_ENTRY: ImageState = ImageState::new(vk::ImageLayout::UNDEFINED, QueueFamily::Device);

const HOST_EXIT: ImageState =
    ImageState::new(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::Device);

fn host_image(
    target: &Image,
    description: ImageDescription,
    ready: Option<Arc<Semaphore>>,
) -> HostImage {
    // SAFETY: Only the host knows its image and the layout of the image. `target` was created with `description` on the
    // host device in `UNDEFINED` layout, and it outlives the embedded renderer. Dropping the embedded renderer waits
    // until the draw is complete. Nothing else waits on a given ready semaphore.
    unsafe {
        HostImage::new(
            target.device(),
            target.handle(),
            description,
            HOST_ENTRY,
            HOST_EXIT,
            ready,
        )
    }
}

fn signaled(semaphore: Arc<Semaphore>) -> Result<Arc<Semaphore>, TestError> {
    let device = semaphore.device();
    let signals = [semaphore.handle()];
    let info = vk::SubmitInfo::default().signal_semaphores(&signals);
    // SAFETY: This thread is the only one that submits to the queue of the host renderer.
    let queue = unsafe { device.queue_handle() };
    // SAFETY: The semaphore is unsignaled and does not have a pending operation. The embedded renderer waits on the signal or
    // holds the semaphore until the queue passes the signal.
    unsafe { device.ash().queue_submit(queue, &[info], vk::Fence::null()) }
        .map_err(TestError::SignalReady)?;
    Ok(semaphore)
}

fn assert_painted_red(host: &mut VulkanRenderer, target: &Image) -> Result<(), TestError> {
    let painted = skia_handoff::SkiaImage {
        image: target.handle(),
        layout: skvk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        format: skvk::Format::R8G8B8A8_UNORM,
        usage: USAGE,
        queue_family: vk::QUEUE_FAMILY_IGNORED,
        conversion: None,
    };
    let skia_safe::ISize { width, height } = SURFACE.dimensions();
    // SAFETY: skia-safe has no safe way to wrap a Vulkan image, because Skia keeps the image without a lifetime.
    // `target` outlives the encoding, which reads the texture back before it returns.
    let texture =
        unsafe { skia_handoff::backend_texture(&painted, (width, height), "embedded target") }?;
    let painted = gpu::images::borrow_texture_from(
        &mut host.context,
        &texture,
        SurfaceOrigin::TopLeft,
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    )
    .ok_or(TestError::Missing("borrowed texture"))?;
    let png = painted
        .encode(&mut *host.context, skia_safe::EncodedImageFormat::PNG, None)
        .ok_or(lavashell_renderer::Error::EncodePng)?;
    assert_red(png.as_bytes())
}

fn embedded(host: &VulkanRenderer) -> Result<EmbeddedVulkanRenderer, TestError> {
    // SAFETY: the embedded renderer exists to draw into images of a host device, and only the host can promise that
    // nothing else submits to its queue. This thread is the only one that submits to the queue of the host renderer.
    Ok(unsafe { EmbeddedVulkanRenderer::new(host.context.device()) }?)
}

#[test]
fn an_embedded_renderer_paints_into_an_image_of_the_host() -> Result<(), TestError> {
    let mut host = VulkanRenderer::headless()?;
    let drawn = description(vk::Format::R8G8B8A8_UNORM);
    let target = Image::new(host.context.device(), &drawn)?;
    let mut embedded = embedded(&host)?;
    let image = host_image(&target, drawn, None);
    EmbeddedVulkanRenderer::check(image.handle(), image.description())?;
    embedded.draw(image, |canvas: &Canvas| fill(canvas, RED))??;
    drop(embedded);
    assert_painted_red(&mut host, &target)
}

#[test]
fn a_failed_signaled_draw_hands_out_a_new_ready_semaphore_for_the_next_draw()
-> Result<(), TestError> {
    let mut host = VulkanRenderer::headless()?;
    let drawn = description(vk::Format::R8G8B8A8_UNORM);
    let sampled = ImageDescription {
        usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::COLOR_ATTACHMENT,
        ..drawn
    };
    let unusable = Image::new(host.context.device(), &sampled)?;
    let target = Image::new(host.context.device(), &drawn)?;
    let mut embedded = embedded(&host)?;
    let failed = embedded.ready_semaphore();
    let image = host_image(&unusable, sampled, Some(signaled(failed.clone())?));
    assert!(matches!(
        embedded.draw(image, |canvas: &Canvas| fill(canvas, RED)),
        Err(Error::EmbeddedImageUsage(_))
    ));
    let ready = embedded.ready_semaphore();
    assert!(!Arc::ptr_eq(&failed, &ready));
    let image = host_image(&target, drawn, Some(signaled(ready)?));
    embedded.draw(image, |canvas: &Canvas| fill(canvas, RED))??;
    drop(embedded);
    assert_painted_red(&mut host, &target)
}

#[test]
fn a_stale_ready_semaphore_is_refused() -> Result<(), TestError> {
    let host = VulkanRenderer::headless()?;
    let drawn = description(vk::Format::R8G8B8A8_UNORM);
    let target = Image::new(host.context.device(), &drawn)?;
    let mut embedded = embedded(&host)?;
    let stale = Semaphore::new(host.context.device())?;
    let image = host_image(&target, drawn, Some(signaled(stale)?));
    assert!(matches!(
        embedded.draw(image, |canvas: &Canvas| fill(canvas, RED)),
        Err(Error::ForeignHostObject)
    ));
    Ok(())
}

#[test]
fn a_host_image_is_checked_for_what_skia_needs_to_draw_into_it() {
    let drawable = description(vk::Format::R8G8B8A8_UNORM);
    let image = vk::Image::from_raw(1);
    assert!(EmbeddedVulkanRenderer::check(image, drawable).is_ok());
    assert!(matches!(
        EmbeddedVulkanRenderer::check(vk::Image::null(), drawable),
        Err(Error::EmbeddedImageHandle)
    ));
    let sampled = ImageDescription {
        usage: vk::ImageUsageFlags::SAMPLED,
        ..drawable
    };
    assert!(matches!(
        EmbeddedVulkanRenderer::check(image, sampled),
        Err(Error::EmbeddedImageUsage(_))
    ));
    let depth = ImageDescription {
        format: vk::Format::D32_SFLOAT,
        ..drawable
    };
    assert!(matches!(
        EmbeddedVulkanRenderer::check(image, depth),
        Err(Error::EmbeddedFormat(_))
    ));
    let valid = drawable.extent;
    for extent in [
        vk::Extent2D { width: 0, ..valid },
        vk::Extent2D { height: 0, ..valid },
        vk::Extent2D {
            width: u32::MAX,
            ..valid
        },
    ] {
        let image_size = ImageDescription { extent, ..drawable };
        assert!(matches!(
            EmbeddedVulkanRenderer::check(image, image_size),
            Err(Error::EmbeddedImageSize(_))
        ));
    }
}

#[test]
fn an_image_exported_by_another_device_is_drawn_without_a_copy() -> Result<(), TestError> {
    let producer = VulkanRenderer::headless()?;
    let mut consumer = VulkanRenderer::headless()?;
    let source = Image::exportable(
        producer.context.device(),
        &description(vk::Format::R8G8B8A8_SRGB),
    )?;
    let external = ExternalImage::release(
        cleared_red(source.image())?,
        source,
        Arc::new(TestLease::default()),
    )?;
    let pending = consumer.import_scene(external, 1, Duration::ZERO)?;
    assert_eq!(pending.completion.status()?, CompletionStatus::Complete);
    let mut painter = consumer.painter(&Fonts::new(lavashell_renderer::SystemFonts::default()))?;
    let mut surface = consumer.offscreen(SURFACE.pixel_size())?;
    paint_scene_image(
        &mut painter,
        surface.canvas(),
        &pending.scene.content,
        SURFACE.bounds(),
    )?;
    let png = consumer.png(&mut surface)?;
    assert_red(&png)?;
    drop(pending);
    consumer.poll_scene_imports()?;
    drop(consumer);
    Ok(())
}

#[test]
fn a_device_without_display_timing_presents_a_timed_frame_at_once() -> Result<(), TestError> {
    let gpu = VulkanRenderer::headless()?;
    assert!(!gpu.supports_presentation_time());
    let requested = Some(Duration::from_nanos(1));
    assert!(gpu.presentation_time(requested)?.is_none());
    Ok(())
}

struct RequestingPresentation(DeviceFeatureRequests);

impl PresentationBackend for RequestingPresentation {
    fn surface_extension(&self) -> Option<&'static std::ffi::CStr> {
        None
    }

    fn feature_requests(&self) -> DeviceFeatureRequests {
        self.0
    }

    fn supports(
        &self,
        _: &PhysicalDevice<'_>,
        _: u32,
    ) -> Result<Presentation, lavashell_vulkan::Error> {
        Ok(Presentation::Supported)
    }

    fn transform(&self) -> Option<vk::SurfaceTransformFlagsKHR> {
        None
    }
}

#[test]
fn the_presenter_creates_its_device_with_the_requested_features_that_the_device_supports()
-> Result<(), TestError> {
    let instance = Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_1,
        extensions: &[],
    })
    .map_err(Error::Instance)?;
    let mut requests = DeviceFeatureRequests::default();
    requests.request(RequestableFeature::DualSourceBlending);
    let device = create_device(&instance, &RequestingPresentation(requests))?;
    let offered = (device.physical_device().features()).map_err(Error::PhysicalDevice)?;
    let dual_source = Features::new([DeviceFeature::DualSourceBlending]);
    assert_eq!(device.features(), dual_source.intersection(offered));
    Ok(())
}
