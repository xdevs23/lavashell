// SPDX-License-Identifier: GPL-3.0-only
use super::damage::{EXTENT, damage, draw_blurred_scene};
use super::parity::{HDR_BOUND, max_hdr_error};
use super::render_target::{TargetOutput, WORKING_OUTPUT, held_render_target};
use super::{
    TestDevice, VulkanTestFailure, output_of, record, reference_frame, rounded, with_test_device,
    working_of,
};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, CompletedFrame, ExecutionPlan, FramePlanner, FrameSceneRef, FrameSession,
    LinearRec2020, OutputColorSpace, OutputEncoding, Paint, PixelBuffer, PixelExtent, PixelRect,
    PixelStorage, ReadbackRequest, UnitInterval, WorkingColor, WorkingPixel,
};
use lavashell_draw_reference::ReferencePrecision;

const fn encoded(
    format: vk::Format,
    color_space: vk::ColorSpaceKHR,
    space: OutputColorSpace,
) -> (TargetOutput, OutputColorSpace) {
    (
        TargetOutput {
            format,
            color_space,
        },
        space,
    )
}

const ENCODED_OUTPUTS: [(TargetOutput, OutputColorSpace); 10] = [
    encoded(
        vk::Format::R8G8B8A8_UNORM,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8,
    ),
    encoded(
        vk::Format::B8G8R8A8_UNORM,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8,
    ),
    encoded(
        vk::Format::R8G8B8A8_SRGB,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
    ),
    encoded(
        vk::Format::B8G8R8A8_SRGB,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
    ),
    encoded(
        vk::Format::R8G8B8A8_UNORM,
        vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT,
        OutputColorSpace::DisplayP3Rgba8,
    ),
    encoded(
        vk::Format::B8G8R8A8_UNORM,
        vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT,
        OutputColorSpace::DisplayP3Rgba8,
    ),
    encoded(
        vk::Format::A2B10G10R10_UNORM_PACK32,
        vk::ColorSpaceKHR::HDR10_ST2084_EXT,
        OutputColorSpace::Rec2020PqRgb10A2,
    ),
    encoded(
        vk::Format::A2R10G10B10_UNORM_PACK32,
        vk::ColorSpaceKHR::HDR10_ST2084_EXT,
        OutputColorSpace::Rec2020PqRgb10A2,
    ),
    encoded(
        vk::Format::R16G16B16A16_SFLOAT,
        vk::ColorSpaceKHR::EXTENDED_SRGB_LINEAR_EXT,
        OutputColorSpace::ScRgbRgba16F,
    ),
    encoded(
        vk::Format::R16G16B16A16_SFLOAT,
        vk::ColorSpaceKHR::BT2020_LINEAR_EXT,
        OutputColorSpace::WorkingRgba16F,
    ),
];

const CODES_AN_F32_TRANSFER_ROUNDS_ACROSS: f64 = 1.0;
const HALF_FLOAT_STEP_THE_ATTACHMENT_MAY_ROUND_BY: f64 = 1.0 / 1024.0;

fn draw_on_render_target(
    output: TargetOutput,
    plan: &ExecutionPlan,
    readback: ReadbackRequest,
) -> Result<CompletedFrame, VulkanTestFailure> {
    with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let mut target = held_render_target(device, plan.extent(), output, [0.0; 4])?;
            Ok(backend.execute_plan(&mut target, plan, readback)?)
        },
    )
}

fn bright_and_translucent_cards(
    session: &mut FrameSession,
) -> Result<FrameSceneRef<'_>, VulkanTestFailure> {
    let bright = WorkingColor::new(LinearRec2020::new(2.5, 1.2, 0.4)?, UnitInterval::new(0.8)?);
    let dim = WorkingColor::from_srgb_u8(40, 120, 230, 90);
    let (card, glass) = (
        rounded([2.0, 3.0, 20.0, 26.0], 5.0)?,
        rounded([12.0, 8.0, 30.0, 30.0], 3.0)?,
    );
    Ok(record(session, PixelExtent::new(32, 32)?, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(card, Paint::solid(bright));
            leaf.fill_rounded_rect(glass, Paint::solid(dim));
        });
    }))
}

fn channel_values(buffer: &PixelBuffer) -> Vec<f64> {
    match buffer.storage() {
        PixelStorage::Rgba16F(pixels) => (pixels.iter())
            .flat_map(|bits| WorkingPixel::from_f16_bits(*bits).channels())
            .collect(),
        PixelStorage::Rgb10A2(pixels) => (pixels.iter())
            .flat_map(|pixel| pixel.codes().map(f64::from))
            .collect(),
        PixelStorage::Rgba8(pixels) => (pixels.iter().flatten())
            .map(|&code| f64::from(code))
            .collect(),
    }
}

fn assert_like_encoded(drawn: &PixelBuffer, expected: &PixelBuffer, space: OutputColorSpace) {
    let pairs = channel_values(drawn)
        .into_iter()
        .zip(channel_values(expected));
    for (at, (drawn, expected)) in pairs.enumerate() {
        let bound = match space.format().code_steps() {
            Some(_) => CODES_AN_F32_TRANSFER_ROUNDS_ACROSS,
            None => HALF_FLOAT_STEP_THE_ATTACHMENT_MAY_ROUND_BY * expected.abs().max(1.0),
        };
        assert!(
            (drawn - expected).abs() <= bound,
            "{space:?}: channel {at} is {drawn}, but the reference encodes {expected}"
        );
    }
}

#[test]
fn vulkan_encodes_each_output_format_of_a_render_target_like_the_reference_encodes_its_working_pixels()
-> Result<(), VulkanTestFailure> {
    let mut session = FrameSession::default();
    let plan = FramePlanner::default().plan(bright_and_translucent_cards(&mut session)?)?;
    let extent = plan.extent();
    for (output, space) in ENCODED_OUTPUTS {
        let drawn = draw_on_render_target(output, &plan, ReadbackRequest::WorkingAndOutputPixels)?;
        let encoding = OutputEncoding::new(space);
        let mut expected = encoding.blank_buffer(extent);
        encoding.encode_region(working_of(&drawn)?, &extent.pixel_range(), &mut expected)?;
        assert_like_encoded(output_of(&drawn)?, &expected, space);
    }
    Ok(())
}

#[test]
fn vulkan_scrgb_and_pq_render_targets_match_the_reference_for_2_5_times_reference_white()
-> Result<(), VulkanTestFailure> {
    let mut session = FrameSession::default();
    let scene = bright_and_translucent_cards(&mut session)?;
    let plan = FramePlanner::default().plan(scene)?;
    let hdr = (ENCODED_OUTPUTS.into_iter()).filter(|(_, space)| {
        matches!(
            space,
            OutputColorSpace::ScRgbRgba16F | OutputColorSpace::Rec2020PqRgb10A2
        )
    });
    for (output, space) in hdr {
        let drawn = draw_on_render_target(output, &plan, ReadbackRequest::OutputPixels)?;
        let reference = reference_frame(ReferencePrecision::ExactF64, scene, space)?;
        let error = max_hdr_error(output_of(&drawn)?, output_of(&reference)?);
        assert!(
            error < HDR_BOUND,
            "{output:?} differs from the reference by {error}"
        );
    }
    Ok(())
}

#[test]
fn vulkan_encodes_nothing_outside_the_damage_of_a_kept_render_target()
-> Result<(), VulkanTestFailure> {
    let [width, height] = EXTENT;
    let extent = PixelExtent::new(width, height)?;
    let readback = ReadbackRequest::OutputPixels;
    let (redrawn, drawn) = with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let mut target = held_render_target(device, extent, WORKING_OUTPUT, [f32::NAN; 4])?;
            draw_blurred_scene(backend, &mut target, 90, Some(damage()?), readback)
        },
    )?;
    let drawn = output_of(&drawn)?;
    let mut encoded = 0_usize;
    for (x, y) in extent.pixels() {
        let pixel = WorkingPixel::from_f16_bits(drawn.pixel_rgba16f(x, y)?);
        let channels = pixel.channels();
        if redrawn.is_some_and(|redrawn| redrawn.overlaps(PixelRect::pixel(x, y))) {
            assert!(
                channels.iter().all(|channel| channel.is_finite()),
                "({x}, {y}) inside the damage keeps the planted NaN: {pixel:?}"
            );
            encoded += 1;
        } else {
            assert!(
                channels.iter().all(|channel| channel.is_nan()),
                "({x}, {y}) outside the damage no longer holds the planted NaN: {pixel:?}"
            );
        }
    }
    assert!(encoded > 0);
    Ok(())
}
