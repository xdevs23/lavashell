// SPDX-License-Identifier: GPL-3.0-only
use super::damage::{EXTENT, damage, draw_blurred_scene, full_repaint};
use super::{
    Lavapipe, VulkanTestFailure, WORKING_STEP_PER_WRITE, lavapipe_device, max_scaled_working_error,
    rect, rounded, with_lavapipe, working_of,
};
use ash::vk;
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, CanvasBackend, ExecutionPlan, FramePlanner, FrameSession,
    HostTarget, OutputColorSpace, Paint, PixelExtent, PixelRect, PositiveScalar, ReadbackRequest,
    WorkingColor, WorkingImage, WorkingPixel,
};
use lavashell_draw_reference::{ReferenceBackend, ReferencePrecision};
use lavashell_draw_vulkan::VulkanDrawBackend;
use lavashell_vulkan::{
    BufferDescription, BufferMemoryKind, BufferUse, BufferUses, Commands, CopyExtent, CopyRegion,
    Device, Features, Image, ImageDescription, ImageState, ImportedImage, QueueFamily,
    RenderTarget,
};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

const TARGET_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
const TARGET_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

fn description(extent: PixelExtent) -> ImageDescription {
    ImageDescription {
        format: TARGET_FORMAT,
        extent: vk::Extent2D {
            width: extent.width(),
            height: extent.height(),
        },
        usage: TARGET_USAGE,
    }
}

fn held_render_target(
    device: &Arc<Device>,
    extent: PixelExtent,
    held: [f32; 4],
) -> Result<RenderTarget, VulkanTestFailure> {
    let image = Image::new(device, &description(extent))?;
    let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    recording.clear(&image, vk::ClearColorValue { float32: held })?;
    recording.transition(&image, ImageState::new(resting, QueueFamily::Device))?;
    let (created, target) = (recording.finish()?).submit_as_render_target(&image, resting)?;
    let _idle_commands: Commands = created.reclaim()?;
    Ok(target)
}

fn draw_into_held_target<Drawn>(
    extent: PixelExtent,
    held: [f32; 4],
    draw: impl FnOnce(&mut VulkanDrawBackend, &mut RenderTarget) -> Result<Drawn, VulkanTestFailure>,
) -> Result<Drawn, VulkanTestFailure> {
    with_lavapipe(
        |Lavapipe {
             device, backend, ..
         }| {
            let mut target = held_render_target(device, extent, held)?;
            draw(backend, &mut target)
        },
    )
}

fn read_by_presenter(target: &mut RenderTarget) -> Result<WorkingImage, VulkanTestFailure> {
    let device = target.image().device().clone();
    let size = target.image().extent();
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
    recording.copy_image_to_buffer(target.image(), &buffer, region)?;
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

fn reference_over(
    held: WorkingColor,
    frames: &[&ExecutionPlan],
    extent: PixelExtent,
) -> Result<WorkingImage, VulkanTestFailure> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(held);
    let filled = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut reference = ReferenceBackend::new(ReferencePrecision::WorkingRgba16F);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _held_frame = reference.execute_plan(&mut target, &filled, ReadbackRequest::None)?;
    for frame in frames {
        let _drawn_frame = reference.execute_plan(&mut target, frame, ReadbackRequest::None)?;
    }
    Ok(target.working().clone())
}

fn assert_like_reference(drawn: &WorkingImage, expected: &WorkingImage, writes: u32) {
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
    let first = card_frame(&mut session, &mut planner, extent, [2.0, 2.0, 9.5, 9.5])?;
    let second = card_frame(&mut session, &mut planner, extent, [6.0, 6.0, 14.5, 13.5])?;
    let premultiplied = held.to_premultiplied().to_f32_array()?;
    let (drawn, presented) = draw_into_held_target(extent, premultiplied, |backend, target| {
        let _first_frame = backend.execute_plan(target, &first, ReadbackRequest::None)?;
        let drawn = backend.execute_plan(target, &second, ReadbackRequest::WorkingPixels)?;
        Ok((drawn, read_by_presenter(target)?))
    })?;
    assert_eq!(&presented, working_of(&drawn)?);
    assert_like_reference(
        &presented,
        &reference_over(held, &[&first, &second], extent)?,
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
    let drawn = card_frame(&mut session, &mut planner, extent, [4.0, 4.0, 12.5, 11.5])?;
    let readback = ReadbackRequest::WorkingPixels;
    let vulkan = with_lavapipe(
        |Lavapipe {
             device, backend, ..
         }| {
            let (producer, _producer_messages) = lavapipe_device(Features::default())?;
            let exportable = Image::exportable(&producer, &description(extent))?;
            let mut recording = Commands::new(&producer)?.record()?;
            recording.discard(exportable.image(), vk::ImageLayout::GENERAL)?;
            let (release, _producer_commands) = exportable.release(recording)?.finish()?;
            let imported = ImportedImage::new(device, &release)?;
            let mut recording = Commands::new(device)?.record()?;
            let image = recording.acquire(&imported, release)?;
            let color = vk::ClearColorValue {
                float32: held.to_premultiplied().to_f32_array()?,
            };
            recording.clear(image.image(), color)?;
            let (created, mut target) = image.submit_as_render_target(recording)?;
            let _idle_commands: Commands = created.reclaim()?;
            Ok(backend.execute_plan(&mut target, &drawn, readback)?)
        },
    )?;
    assert_like_reference(
        working_of(&vulkan)?,
        &reference_over(held, &[&drawn], extent)?,
        2,
    );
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
    let partial =
        translucent_cards_and_a_far_backdrop(&mut FrameSession::default(), extent, damage)?;
    let readback = ReadbackRequest::WorkingPixels;
    let premultiplied = held.to_premultiplied().to_f32_array()?;
    let drawn = draw_into_held_target(extent, premultiplied, |backend, target| {
        Ok(backend.execute_plan(target, &partial, readback)?)
    })?;
    let drawn = working_of(&drawn)?;
    assert_like_reference(drawn, &reference_over(held, &[&partial], extent)?, 2);
    let untouched = drawn.pixel(0, 0);
    for (x, y) in extent.pixels() {
        if !damage.overlaps(PixelRect::pixel(x, y)) {
            assert_eq!(drawn.pixel(x, y), untouched, "({x}, {y})");
        }
    }
    Ok(())
}

#[test]
fn vulkan_never_reads_texels_outside_the_damage() -> Result<(), VulkanTestFailure> {
    let [width, height] = EXTENT;
    let extent = PixelExtent::new(width, height)?;
    let readback = ReadbackRequest::WorkingPixels;
    let ((redrawn, partial), full) =
        draw_into_held_target(extent, [f32::NAN; 4], |backend, target| {
            let partial = draw_blurred_scene(backend, target, 90, Some(damage()?), readback)?;
            Ok((partial, full_repaint(backend, 90)?))
        })?;
    let (partial, full) = (working_of(&partial)?, working_of(&full)?);
    let mut damaged = 0_usize;
    for (x, y) in extent.pixels() {
        let pixel = partial.pixel(x, y);
        if redrawn.is_some_and(|redrawn| redrawn.overlaps(PixelRect::pixel(x, y))) {
            assert!(
                pixel.channels().iter().all(|channel| channel.is_finite()),
                "({x}, {y}) contains the planted NaN: {pixel:?}"
            );
            assert_eq!(pixel, full.pixel(x, y), "({x}, {y})");
            damaged += 1;
        } else {
            assert!(
                pixel.channels().iter().all(|channel| channel.is_nan()),
                "({x}, {y}) outside the damage no longer holds the planted NaN: {pixel:?}"
            );
        }
    }
    assert!(damaged > 0);
    Ok(())
}
