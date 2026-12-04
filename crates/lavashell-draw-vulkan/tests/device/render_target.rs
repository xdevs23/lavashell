// SPDX-License-Identifier: GPL-3.0-only
use super::{
    TestDevice, VulkanTestFailure, WORKING_STEP_PER_WRITE, max_scaled_working_error, open_device,
    output_of, rect, rounded, with_test_device, working_of,
};
use ash::vk;
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, CanvasBackend, ExecutionPlan, FramePlanner, FrameSession,
    HostTarget, OutputColorSpace, Paint, PixelExtent, PixelRect, PositiveScalar, ReadbackRequest,
    WorkingColor, WorkingImage, WorkingPixel,
};
use lavashell_draw_reference::{ReferenceBackend, ReferencePrecision};
use lavashell_draw_vulkan::VulkanDrawBackend;
use lavashell_enum_values::FlagSet;
use lavashell_ids::SurfaceKey;
use lavashell_vulkan::{
    BufferDescription, BufferMemoryKind, BufferUse, BufferUses, Commands, CopyExtent, CopyRegion,
    Device, ExternalRelease, Features, Image, ImageDescription, ImageState, ImportedImage,
    LentRelease, QueueFamily, ReleaseLender, RenderTarget,
};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

struct ProducerGone;

impl ReleaseLender for ProducerGone {
    fn take_back(&self, _freed_as_no_producer_takes_it: ExternalRelease) {}
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TargetOutput {
    pub(super) format: vk::Format,
    pub(super) color_space: vk::ColorSpaceKHR,
}

pub(super) const WORKING_OUTPUT: TargetOutput = TargetOutput {
    format: vk::Format::R16G16B16A16_SFLOAT,
    color_space: vk::ColorSpaceKHR::BT2020_LINEAR_EXT,
};

const TARGET_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

fn description(extent: PixelExtent, format: vk::Format) -> ImageDescription {
    ImageDescription {
        format,
        extent: vk::Extent2D {
            width: extent.width(),
            height: extent.height(),
        },
        usage: TARGET_USAGE,
    }
}

pub(super) fn held_render_target(
    device: &Arc<Device>,
    extent: PixelExtent,
    output: TargetOutput,
    held: [f32; 4],
) -> Result<RenderTarget, VulkanTestFailure> {
    let image = Image::new(device, &description(extent, output.format))?;
    let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    recording.clear(&image, vk::ClearColorValue { float32: held })?;
    recording.transition(&image, ImageState::new(resting, QueueFamily::Device))?;
    let (created, target) =
        (recording.finish()?).submit_as_render_target(&image, resting, output.color_space)?;
    let _idle_commands: Commands = created.reclaim()?;
    Ok(target)
}

pub(super) fn draw_into_held_target<Drawn>(
    extent: PixelExtent,
    held: [f32; 4],
    draw: impl FnOnce(&mut VulkanDrawBackend, &mut RenderTarget) -> Result<Drawn, VulkanTestFailure>,
) -> Result<Drawn, VulkanTestFailure> {
    with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let mut target = held_render_target(device, extent, WORKING_OUTPUT, held)?;
            draw(backend, &mut target)
        },
    )
}

pub(super) fn read_by_presenter(
    target: &mut RenderTarget,
) -> Result<WorkingImage, VulkanTestFailure> {
    let device = target.device().clone();
    let size = target.extent();
    let extent = PixelExtent::new(size.width, size.height)?;
    let bytes = extent.pixel_count() * size_of::<[u16; 4]>();
    let buffer = lavashell_vulkan::Buffer::new(
        &device,
        BufferDescription {
            size: NonZeroU64::try_from(u64::try_from(bytes)?)?,
            uses: BufferUses::new([BufferUse::TransferDestination]),
            memory: BufferMemoryKind::HostReadback,
        },
    )?;
    let region = CopyRegion::at_origin(CopyExtent {
        width: NonZeroU32::try_from(size.width)?,
        height: NonZeroU32::try_from(size.height)?,
    });
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_render_target(target)?;
    recording.copy_image_to_buffer(&*target, &buffer, region)?;
    let _idle_commands: Commands = (recording.finish()?)
        .submit_with_render_target(target)?
        .reclaim()?;
    let read = buffer.read(0, bytes)?;
    let (texels, _partial_texel) = read.as_chunks::<{ size_of::<[u16; 4]>() }>();
    let mut image = WorkingImage::transparent(extent);
    for ((x, y), texel) in extent.pixels().zip(texels) {
        *image.pixel_mut(x, y) = WorkingPixel::from_f16_bits(bytemuck::cast(*texel));
    }
    Ok(image)
}

fn card_frame(
    session: &mut FrameSession,
    planner: &mut FramePlanner,
    extent: PixelExtent,
    edges: [f64; 4],
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let card = rounded(edges, 2.0)?;
    let mut draft = session.begin(extent);
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(
            card,
            Paint::solid(WorkingColor::from_srgb_u8(240, 40, 40, 128)),
        );
    });
    Ok(planner.plan(draft.finish_borrowed())?)
}

fn held_frame(
    session: &mut FrameSession,
    held: WorkingColor,
    extent: PixelExtent,
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let mut draft = session.begin(extent);
    draft.clear(held);
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

pub(super) fn reference_of(
    frames: &[&ExecutionPlan],
    extent: PixelExtent,
) -> Result<WorkingImage, VulkanTestFailure> {
    let programs = super::programs::registered_programs()?;
    let mut reference =
        ReferenceBackend::with_programs(ReferencePrecision::WorkingRgba16F, programs);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    for frame in frames {
        let _drawn_frame = reference.execute_plan(&mut target, frame, ReadbackRequest::None)?;
    }
    Ok(target.working().clone())
}

pub(super) fn assert_like_reference(drawn: &WorkingImage, expected: &WorkingImage, writes: u32) {
    let error = max_scaled_working_error(drawn, expected);
    assert!(
        error <= WORKING_STEP_PER_WRITE * f64::from(writes),
        "the drawn render target differs from the reference by {error}"
    );
}

#[test]
fn vulkan_draws_two_frames_into_one_render_target() -> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(16, 16)?;
    let held = WorkingColor::from_srgb_u8(30, 90, 200, 255);
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let filled = held_frame(&mut session, held, extent)?;
    let first = card_frame(&mut session, &mut planner, extent, [2.0, 2.0, 9.5, 9.5])?;
    let second = card_frame(&mut session, &mut planner, extent, [6.0, 6.0, 14.5, 13.5])?;
    let (drawn, presented) = draw_into_held_target(extent, [0.0; 4], |backend, target| {
        let _held_frame = backend.execute_plan(target, &filled, ReadbackRequest::None)?;
        let _first_frame = backend.execute_plan(target, &first, ReadbackRequest::None)?;
        let drawn = backend.execute_plan(target, &second, ReadbackRequest::WorkingPixels)?;
        Ok((drawn, read_by_presenter(target)?))
    })?;
    assert_like_reference(&presented, working_of(&drawn)?, 1);
    assert_like_reference(
        &presented,
        &reference_of(&[&filled, &first, &second], extent)?,
        3,
    );
    Ok(())
}

#[test]
fn vulkan_draws_into_a_render_target_that_rests_in_the_external_queue_family()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(16, 16)?;
    let held = WorkingColor::from_srgb_u8(30, 90, 200, 255);
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let filled = held_frame(&mut session, held, extent)?;
    let card = card_frame(&mut session, &mut planner, extent, [4.0, 4.0, 12.5, 11.5])?;
    let readback = ReadbackRequest::WorkingPixels;
    let vulkan = with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let (producer, _producer_messages) = open_device(Features::default())?;
            let exportable =
                Image::exportable(&producer, &description(extent, WORKING_OUTPUT.format))?;
            let mut recording = Commands::new(&producer)?.record()?;
            recording.discard(&exportable, vk::ImageLayout::GENERAL)?;
            let (release, _producer_commands) = exportable.release(recording)?.finish()?;
            let imported = ImportedImage::new(device, &release)?;
            let mut recording = Commands::new(device)?.record()?;
            let lent = LentRelease::new(release, Arc::new(ProducerGone));
            let image = recording.acquire(&imported, lent, vk::ImageLayout::GENERAL)?;
            let (created, mut target) =
                image.submit_as_render_target(recording, WORKING_OUTPUT.color_space)?;
            let _idle_commands: Commands = created.reclaim()?;
            let _held_frame = backend.execute_plan(&mut target, &filled, ReadbackRequest::None)?;
            let drawn = backend.execute_plan(&mut target, &card, readback)?;
            Ok((drawn, read_by_presenter(&mut target)?))
        },
    )?;
    let (drawn, presented) = vulkan;
    assert_like_reference(&presented, working_of(&drawn)?, 1);
    assert_like_reference(&presented, &reference_of(&[&filled, &card], extent)?, 2);
    Ok(())
}

fn translucent_cards_and_a_far_backdrop(
    session: &mut FrameSession,
    extent: PixelExtent,
    damage: PixelRect,
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let inside = rounded([14.0, 12.0, 26.0, 18.0], 2.0)?;
    let beside = rounded([30.0, 10.0, 40.0, 20.0], 0.0)?;
    let far = BackdropBlur {
        region: rounded([46.0, 46.0, 56.0, 56.0], 0.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let translucent = Paint::solid(WorkingColor::from_srgb_u8(240, 40, 40, 128));
    let mut draft = session.begin(extent);
    draft.set_damage(damage);
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(inside, translucent.clone());
        leaf.fill_rounded_rect(beside, translucent);
        leaf.backdrop_blur(far);
    });
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

#[test]
fn vulkan_keeps_the_pixels_of_a_render_target_outside_the_damage_and_repaints_the_pixels_inside()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(56, 56)?;
    let damage = rect(10.0, 8.0, 30.0, 24.0)?;
    let held = WorkingColor::from_srgb_u8(30, 90, 200, 255);
    let mut session = FrameSession::default();
    let filled = held_frame(&mut session, held, extent)?;
    let partial = translucent_cards_and_a_far_backdrop(&mut session, extent, damage)?;
    let premultiplied = held.to_premultiplied().to_f32_array()?;
    let drawn = draw_into_held_target(extent, premultiplied, |backend, target| {
        let _partial_frame = backend.execute_plan(target, &partial, ReadbackRequest::None)?;
        read_by_presenter(target)
    })?;
    assert_like_reference(&drawn, &reference_of(&[&filled, &partial], extent)?, 2);
    let untouched = drawn.pixel(0, 0);
    for (x, y) in extent.pixels() {
        if !damage.overlaps(PixelRect::pixel(x, y)) {
            assert_eq!(drawn.pixel(x, y), untouched, "({x}, {y})");
        }
    }
    Ok(())
}

fn frosted_card_over_a_translucent_clear(
    extent: PixelExtent,
    damage: Option<PixelRect>,
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let card = rounded([4.0, 4.0, 30.0, 30.0], 3.0)?;
    let frost = BackdropBlur {
        region: rounded([16.0, 16.0, 48.0, 48.0], 0.0)?,
        sigma: PositiveScalar::new(3.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(240, 240, 240, 100));
    if let Some(damage) = damage {
        draft.set_damage(damage);
    }
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(
            card,
            Paint::solid(WorkingColor::from_srgb_u8(240, 40, 40, 128)),
        );
        leaf.backdrop_blur(frost);
    });
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

fn hosted_render_target(
    device: &Arc<Device>,
    extent: PixelExtent,
    hosted: [f32; 4],
) -> Result<RenderTarget, VulkanTestFailure> {
    let decodable = ImageDescription {
        usage: TARGET_USAGE | vk::ImageUsageFlags::SAMPLED,
        ..description(extent, WORKING_OUTPUT.format)
    };
    let image = Image::new(device, &decodable)?;
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    recording.clear(&image, vk::ClearColorValue { float32: hosted })?;
    let exit = ImageState::new(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::Device);
    let (cleared, host) = (recording.finish()?).submit_as_host_image(&image, exit)?;
    let _idle_commands: Commands = cleared.reclaim()?;
    let target = RenderTarget::hosted(SurfaceKey::unique(), host, WORKING_OUTPUT.color_space)?;
    assert!(target.starts_from_its_pixels());
    Ok(target)
}

fn damaged_pixels_of(image: &WorkingImage, damage: PixelRect) -> WorkingImage {
    let mut damaged = WorkingImage::transparent(image.extent());
    for (x, y) in image.extent().pixels() {
        if damage.overlaps(PixelRect::pixel(x, y)) {
            *damaged.pixel_mut(x, y) = image.pixel(x, y);
        }
    }
    damaged
}

#[test]
fn vulkan_redraws_a_damage_over_a_backdrop_on_the_clear_over_the_pixels_a_hosted_target_starts_from()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(56, 56)?;
    let damage = rect(30.0, 30.0, 34.0, 34.0)?;
    let hosted = WorkingColor::from_srgb_u8(30, 90, 200, 255)
        .to_premultiplied()
        .to_f32_array()?;
    let whole = frosted_card_over_a_translucent_clear(extent, None)?;
    let partial = frosted_card_over_a_translucent_clear(extent, Some(damage))?;
    assert_eq!(partial.metrics().offscreen_targets, 1);
    let (repainted, redrawn) = with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let mut drawn_on_host_pixels = |plan: &ExecutionPlan| {
                let mut target = hosted_render_target(device, extent, hosted)?;
                let drawn =
                    backend.execute_plan(&mut target, plan, ReadbackRequest::WorkingPixels)?;
                Ok::<_, VulkanTestFailure>(damaged_pixels_of(working_of(&drawn)?, damage))
            };
            Ok((
                drawn_on_host_pixels(&whole)?,
                drawn_on_host_pixels(&partial)?,
            ))
        },
    )?;
    assert_ne!(
        repainted.pixel(32, 32),
        WorkingColor::from_srgb_u8(240, 240, 240, 100).to_premultiplied()
    );
    assert_like_reference(&redrawn, &repainted, 2);
    Ok(())
}

fn translucent_card_over_an_opaque_clear(
    extent: PixelExtent,
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let card = rounded([3.0, 5.0, 50.5, 41.5], 4.0)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(30, 90, 200, 255));
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(
            card,
            Paint::solid(WorkingColor::from_srgb_u8(240, 40, 40, 128)),
        );
    });
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

#[test]
fn vulkan_encodes_every_pixel_of_a_target_that_does_not_keep_its_pixels()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(56, 56)?;
    let poison = WorkingColor::from_srgb_u8(0, 255, 0, 255)
        .to_premultiplied()
        .to_f32_array()?;
    let whole = translucent_card_over_an_opaque_clear(extent)?;
    let output = with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let mut target = hosted_render_target(device, extent, poison)?;
            assert!(!target.keeps_its_pixels());
            let drawn = backend.execute_plan(&mut target, &whole, ReadbackRequest::OutputPixels)?;
            let encoded = output_of(&drawn)?;
            let mut output = WorkingImage::transparent(extent);
            for (x, y) in extent.pixels() {
                *output.pixel_mut(x, y) = WorkingPixel::from_f16_bits(encoded.pixel_rgba16f(x, y)?);
            }
            Ok(output)
        },
    )?;
    assert_like_reference(&output, &reference_of(&[&whole], extent)?, 1);
    Ok(())
}
