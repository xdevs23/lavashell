// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_enum_values::FlagSet;
use lavashell_ids::SurfaceKey;
use lavashell_test_ash::create_headless_surface;

struct HeadlessWindow;

// SAFETY: A `Surface` destroys the handle that `create_surface` returns and cannot check it, so the trait is unsafe.
// `create_surface` creates a new headless surface of `instance`, and only the `Surface` that receives it destroys it.
// A headless surface has no native window that could be destroyed before it.
unsafe impl Window for HeadlessWindow {
    fn create_surface(&self, instance: &Instance) -> Result<vk::SurfaceKHR, Error> {
        instance.require(&[ash::ext::headless_surface::NAME])?;
        // SAFETY: The instance is alive and has the extension enabled, as `require` checked, and the `Surface` that
        // receives the handle destroys it before the instance.
        unsafe { create_headless_surface(instance.entry(), instance.ash()) }
            .map_err(Error::CreateSurface)
    }
}

fn headless_swapchain() -> Result<(RequireNoReportedErrors, Swapchain), TestError> {
    let extensions = Surface::instance_extensions(ash::ext::headless_surface::NAME);
    let (instance, errors) = validated_instance(vk::API_VERSION_1_1, &extensions)?;
    let surface = Surface::new(&instance, Arc::new(HeadlessWindow))?;
    let (physical, queue_family) = sole_graphics_device(&instance)?;
    let device = Device::create(
        physical,
        &DeviceRequest {
            queue_family,
            extensions: &Swapchain::device_extensions(),
            features: Features::new([DeviceFeature::SwapchainMaintenance]),
        },
    )?;
    let capabilities = surface.capabilities(&device)?;
    let format = (surface.formats(&device)?.first().copied()).ok_or(TestError::NoSurfaceFormat)?;
    let request = SwapchainRequest {
        min_image_count: capabilities.min_image_count,
        format,
        extent: capabilities.min_image_extent,
        usage: vk::ImageUsageFlags::COLOR_ATTACHMENT,
        transform: capabilities.current_transform,
        composite_alpha: vk::CompositeAlphaFlagsKHR::OPAQUE,
        present_mode: vk::PresentModeKHR::FIFO,
    };
    Ok((errors, Swapchain::new(&device, &surface, request, None)?))
}

#[test]
fn a_swapchain_hands_out_each_image_once_while_none_is_presented() -> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    let mut indices = Vec::new();
    while let Acquisition::Image(image) = swapchain.acquire()? {
        assert!(!indices.contains(&image.index()));
        indices.push(image.index());
        drop(image);
        assert!(indices.len() <= swapchain.images().len());
    }
    assert_ne!(indices, [] as [u32; 0]);
    Ok(())
}

fn acquired(swapchain: &mut Swapchain) -> Result<AcquiredImage, TestError> {
    for _ in 0..=swapchain.images().len() {
        match swapchain.acquire()? {
            Acquisition::Image(image) => return Ok(image),
            Acquisition::NotReady => {}
            Acquisition::OutOfDate => break,
        }
    }
    Err(TestError::NoSwapchainImage)
}

fn presentable(image: &AcquiredImage) -> Result<Recorded, TestError> {
    let mut recording = Commands::new(image.image().device())?.record()?;
    recording.discard(image.image(), vk::ImageLayout::PRESENT_SRC_KHR)?;
    Ok(recording.finish()?)
}

fn present(swapchain: &mut Swapchain, image: AcquiredImage) -> Result<(), TestError> {
    let drawing = presentable(&image)?.submit_for_presentation(image)?;
    let (_shown_or_out_of_date, completion) = swapchain.present(drawing, None)?;
    Ok(completion.wait()?)
}

fn semaphores(image: &AcquiredImage) -> [vk::Semaphore; 2] {
    [image.ready_semaphore(), image.finished_semaphore()]
}

fn held_until_not_ready(swapchain: &mut Swapchain) -> Result<Vec<AcquiredImage>, TestError> {
    let mut held = Vec::new();
    while let Acquisition::Image(image) = swapchain.acquire()? {
        held.push(image);
    }
    Ok(held)
}

#[test]
fn a_frame_drawn_for_another_swapchain_is_not_presented() -> Result<(), TestError> {
    let (_drawn_for_errors, mut drawn_for) = headless_swapchain()?;
    let (_other_errors, mut other) = headless_swapchain()?;
    let image = acquired(&mut drawn_for)?;
    let drawing = presentable(&image)?.submit_for_presentation(image)?;
    assert!(matches!(
        other.present(drawing, None),
        Err(Error::ForeignObject)
    ));
    Ok(())
}

#[test]
fn a_recording_of_another_image_is_not_submitted_for_presentation() -> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    let mut held = held_until_not_ready(&mut swapchain)?;
    let (Some(drawn), Some(presented)) = (held.pop(), held.pop()) else {
        return Err(TestError::NoSwapchainImage);
    };
    let recorded = presentable(&drawn)?;
    assert!(matches!(
        recorded.submit_for_presentation(presented),
        Err(Error::ForeignObject)
    ));
    Ok(())
}

#[test]
fn a_recording_that_leaves_the_image_unpresentable_is_not_submitted() -> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    let image = acquired(&mut swapchain)?;
    let mut recording = Commands::new(image.image().device())?.record()?;
    recording.discard(image.image(), vk::ImageLayout::GENERAL)?;
    assert!(matches!(
        recording.finish()?.submit_for_presentation(image),
        Err(Error::NotPresentable(vk::ImageLayout::GENERAL))
    ));
    Ok(())
}

#[test]
fn the_next_acquisition_reuses_the_semaphores_of_the_oldest_completed_frame()
-> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    let first = acquired(&mut swapchain)?;
    let second = acquired(&mut swapchain)?;
    let oldest = semaphores(&first);
    assert_ne!(oldest, semaphores(&second));
    present(&mut swapchain, first)?;
    present(&mut swapchain, second)?;
    swapchain.images()[0].device().wait_idle()?;
    assert_eq!(oldest, semaphores(&acquired(&mut swapchain)?));
    Ok(())
}

#[test]
fn the_semaphores_of_a_not_ready_acquisition_are_reused_by_the_next_acquisition()
-> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    let held = held_until_not_ready(&mut swapchain)?;
    let presented = held.iter().map(semaphores).collect::<Vec<_>>();
    for image in held {
        present(&mut swapchain, image)?;
    }
    swapchain.images()[0].device().wait_idle()?;
    let after_not_ready = acquired(&mut swapchain)?;
    assert!(!presented.contains(&semaphores(&after_not_ready)));
    let after_reuse = acquired(&mut swapchain)?;
    assert_eq!(presented.first(), Some(&semaphores(&after_reuse)));
    Ok(())
}

fn presenting_target(swapchain: &mut Swapchain) -> Result<RenderTarget, TestError> {
    let color_space = swapchain.request().format.color_space;
    Ok(RenderTarget::presenting(
        SurfaceKey::unique(),
        acquired(swapchain)?,
        color_space,
    ))
}

fn draw_into(target: &mut RenderTarget) -> Result<Submitted, TestError> {
    let mut recording = Commands::new(target.image().device())?.record()?;
    recording.track_render_target(target)?;
    Ok(recording.finish()?.submit_with_render_target(target)?)
}

#[test]
fn a_frame_drawn_into_the_render_target_of_a_swapchain_image_is_presented() -> Result<(), TestError>
{
    let (_errors, mut swapchain) = headless_swapchain()?;
    let mut target = presenting_target(&mut swapchain)?;
    assert!(!target.keeps_its_pixels());
    let drawn = draw_into(&mut target)?;
    let (_shown_or_out_of_date, completion) =
        swapchain.present(target.into_presentation()?, None)?;
    completion.wait()?;
    let _idle_commands: Commands = drawn.reclaim()?;
    Ok(())
}

#[test]
fn the_render_target_of_a_swapchain_image_takes_one_frame_and_presents_only_after_it()
-> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    assert!(matches!(
        presenting_target(&mut swapchain)?.into_presentation(),
        Err(Error::RenderTarget(RenderTargetError::NotDrawn))
    ));
    let mut target = presenting_target(&mut swapchain)?;
    let _drawn = draw_into(&mut target)?;
    let mut recording = Commands::new(target.image().device())?.record()?;
    assert!(matches!(
        recording.track_render_target(&target),
        Err(Error::RenderTarget(RenderTargetError::Drawn))
    ));
    Ok(())
}

#[test]
fn display_timing_queries_return_empty_and_timed_present_requires_the_extension()
-> Result<(), TestError> {
    let (_errors, mut swapchain) = headless_swapchain()?;
    assert!(!swapchain.supports_display_timing());
    assert_eq!(swapchain.refresh_cycle_duration()?, None);
    assert_eq!(swapchain.take_past_presentation_timings()?, []);
    let image = acquired(&mut swapchain)?;
    let drawing = presentable(&image)?.submit_for_presentation(image)?;
    assert!(matches!(
        swapchain.present(
            drawing,
            Some(PresentTiming {
                present_id: 1,
                desired_present_time: None,
            })
        ),
        Err(Error::MissingExtension(name)) if name == ash::google::display_timing::NAME
    ));
    Ok(())
}
