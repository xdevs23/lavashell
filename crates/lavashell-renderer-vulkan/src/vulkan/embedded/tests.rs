// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::VulkanRenderer;
use crate::test_error::TestError;
use crate::vulkan::tests::description;
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, FramePlanner, FrameSession, LeafDraft, Paint, PixelBuffer,
    PixelExtent, PixelRect, PositiveScalar, ReadbackPixels, RoundedRect, WorkingColor,
};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    Buffer, BufferDescription, BufferMemoryKind, BufferUse, BufferUses, Commands, CopyExtent,
    CopyRegion, Image, ImageState, QueueFamily,
};
use std::num::{NonZeroU32, NonZeroU64};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const GPU_CODE_STEPS_FROM_THE_REFERENCE: u8 = 1;

const COPIED_OUT: ImageState =
    ImageState::new(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::Device);

fn embedded(device: &Arc<Device>) -> Result<EmbeddedVulkanRenderer, TestError> {
    let mut registered = Store::default();
    lavashell_draw_vulkan::register::register(&mut registered);
    Ok(EmbeddedVulkanRenderer::new(device, &registered)?)
}

fn host_image(device: &Arc<Device>) -> Result<Arc<Image>, TestError> {
    Ok(Image::new(
        device,
        &description(vk::Format::R8G8B8A8_UNORM),
    )?)
}

fn pixel_extent(extent: vk::Extent2D) -> Result<PixelExtent, TestError> {
    Ok(PixelExtent::new(extent.width, extent.height)?)
}

fn filled_host_image(
    image: &Arc<Image>,
    pixel_in_column: impl Fn(u32) -> [u8; 4],
) -> Result<HostImage, TestError> {
    let (device, extent) = (image.device(), image.extent());
    let pixels = pixel_extent(extent)?.pixels();
    let bytes: Vec<u8> = pixels.flat_map(|(x, _)| pixel_in_column(x)).collect();
    let size = NonZeroU64::try_from(u64::try_from(bytes.len())?)?;
    let uses = BufferUses::new([BufferUse::TransferSource]);
    let memory = BufferMemoryKind::HostUpload;
    let buffer = Buffer::new(device, BufferDescription { size, uses, memory })?;
    buffer.write(0, &bytes)?;
    let region = CopyRegion {
        x: 0,
        y: 0,
        extent: CopyExtent {
            width: NonZeroU32::try_from(extent.width)?,
            height: NonZeroU32::try_from(extent.height)?,
        },
    };
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    recording.copy_buffer_to_image(&buffer, image, region)?;
    let (_copied, host) = (recording.finish()?).submit_as_host_image(image, COPIED_OUT)?;
    Ok(host)
}

fn planned(
    extent: vk::Extent2D,
    build: impl FnOnce(&mut LeafDraft),
) -> Result<ExecutionPlan, TestError> {
    planned_on_clear(WorkingColor::TRANSPARENT, extent, build)
}

fn planned_on_clear(
    clear: WorkingColor,
    extent: vk::Extent2D,
    build: impl FnOnce(&mut LeafDraft),
) -> Result<ExecutionPlan, TestError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(pixel_extent(extent)?);
    draft.clear(clear);
    draft.draw(build);
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

fn whole(extent: vk::Extent2D) -> Result<RoundedRect, TestError> {
    Ok(RoundedRect::sharp(PixelRect::from_extent(pixel_extent(
        extent,
    )?)))
}

fn left_of(column: u32, extent: vk::Extent2D) -> Result<RoundedRect, TestError> {
    let (right, bottom) = (f64::from(column), f64::from(extent.height));
    Ok(RoundedRect::sharp(PixelRect::from_edges(
        0.0, 0.0, right, bottom,
    )?))
}

fn working(color: [u8; 4]) -> WorkingColor {
    let [red, green, blue, alpha] = color;
    WorkingColor::from_srgb_u8(red, green, blue, alpha)
}

fn solid(color: [u8; 4]) -> Paint {
    Paint::solid(working(color))
}

fn drawn_pixels(
    embedded: &mut EmbeddedVulkanRenderer,
    host: HostImage,
    plan: &ExecutionPlan,
) -> Result<PixelBuffer, TestError> {
    let color_space = vk::ColorSpaceKHR::SRGB_NONLINEAR;
    let drawn = embedded.draw(host, color_space, plan, ReadbackRequest::OutputPixels)?;
    match drawn.readback {
        ReadbackPixels::Output(pixels) => Ok(pixels),
        ReadbackPixels::None
        | ReadbackPixels::Working(_)
        | ReadbackPixels::WorkingAndOutput { .. } => {
            Err(TestError::Missing("the pixels of the host image"))
        }
    }
}

fn pixels_unlike(
    pixels: &PixelBuffer,
    extent: vk::Extent2D,
    expected_in_column: impl Fn(u32) -> [u8; 4],
) -> Result<Vec<(u32, u32)>, TestError> {
    let mut unlike = Vec::new();
    for (x, y) in pixel_extent(extent)?.pixels() {
        let drawn = pixels.pixel_rgba8(x, y)?;
        if (drawn.into_iter().zip(expected_in_column(x)))
            .any(|(drawn, expected)| drawn.abs_diff(expected) > GPU_CODE_STEPS_FROM_THE_REFERENCE)
        {
            unlike.push((x, y));
        }
    }
    Ok(unlike)
}

#[test]
fn a_frame_drawn_into_a_host_image_through_the_registered_backend_covers_the_image_in_its_color()
-> Result<(), TestError> {
    let gpu = VulkanRenderer::headless()?;
    let device = gpu.device();
    let mut embedded = embedded(device)?;
    let image = host_image(device)?;
    let extent = image.extent();
    let host = HostImage::discarding(&image, COPIED_OUT, device.signal_semaphore()?);
    let covered = whole(extent)?;
    let plan = planned(extent, |leaf| leaf.fill_rounded_rect(covered, solid(GREEN)))?;
    let pixels = drawn_pixels(&mut embedded, host, &plan)?;
    assert_eq!(pixels_unlike(&pixels, extent, |_| GREEN)?, []);
    Ok(())
}

#[test]
fn an_overlay_over_a_filled_host_image_keeps_the_host_pixels_where_nothing_draws()
-> Result<(), TestError> {
    let gpu = VulkanRenderer::headless()?;
    let device = gpu.device();
    let mut embedded = embedded(device)?;
    let image = host_image(device)?;
    let extent = image.extent();
    let middle = extent.width / 2;
    let host = filled_host_image(&image, |_| GREEN)?;
    let left = left_of(middle, extent)?;
    let plan = planned(extent, |leaf| leaf.fill_rounded_rect(left, solid(RED)))?;
    let pixels = drawn_pixels(&mut embedded, host, &plan)?;
    let expected = |x| if x < middle { RED } else { GREEN };
    assert_eq!(pixels_unlike(&pixels, extent, expected)?, []);
    Ok(())
}

#[test]
fn an_opaque_clear_over_a_filled_host_image_covers_the_host_pixels() -> Result<(), TestError> {
    let gpu = VulkanRenderer::headless()?;
    let device = gpu.device();
    let mut embedded = embedded(device)?;
    let image = host_image(device)?;
    let extent = image.extent();
    let host = filled_host_image(&image, |_| GREEN)?;
    let plan = planned_on_clear(working(RED), extent, |_| {})?;
    let pixels = drawn_pixels(&mut embedded, host, &plan)?;
    assert_eq!(pixels_unlike(&pixels, extent, |_| RED)?, []);
    Ok(())
}

#[test]
fn a_backdrop_blur_over_a_filled_host_image_mixes_the_host_pixels_across_their_edge()
-> Result<(), TestError> {
    let gpu = VulkanRenderer::headless()?;
    let device = gpu.device();
    let mut embedded = embedded(device)?;
    let image = host_image(device)?;
    let extent = image.extent();
    let middle = extent.width / 2;
    let host = filled_host_image(&image, |x| if x < middle { RED } else { GREEN })?;
    let blur = BackdropBlur {
        region: whole(extent)?,
        sigma: PositiveScalar::new(1.5)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let plan = planned(extent, |leaf| leaf.backdrop_blur(blur))?;
    let pixels = drawn_pixels(&mut embedded, host, &plan)?;
    for y in 0..extent.height {
        for x in [middle - 1, middle] {
            let [red, green, ..] = pixels.pixel_rgba8(x, y)?;
            assert!(
                red > 0 && green > 0,
                "({x}, {y}) holds red {red} and green {green}"
            );
        }
    }
    Ok(())
}
