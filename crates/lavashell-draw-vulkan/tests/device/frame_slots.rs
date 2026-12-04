// SPDX-License-Identifier: GPL-3.0-only
use super::device_target::{HeldTarget, TargetOutput};
use super::{TestDevice, VulkanTestFailure, rounded, with_test_device};
use ash::vk;
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, CanvasBackend, ExecutionPlan, FramePlanner, FrameSession, Group,
    LeafDraft, Paint, PixelExtent, PositiveScalar, UnitInterval, WorkingColor,
};
use lavashell_draw_vulkan::VulkanDrawBackend;
use lavashell_vulkan::{ColorFormat, Device, MemoryInUse, RenderTarget};

const CARDS_PER_FRAME: [u32; 3] = [1, 12, 40];
pub(super) const PRESENTED_OUTPUT: TargetOutput = TargetOutput {
    format: ColorFormat::B8G8R8A8Unorm,
    color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
};

fn cards_over_a_backdrop(
    extent: PixelExtent,
    cards: u32,
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let cards = (0..cards)
        .map(|index| {
            let x = f64::from(index % 10) * 16.0;
            let y = f64::from(index / 10) * 16.0;
            rounded([x, y, x + 12.0, y + 12.0], 3.0)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let backdrop = BackdropBlur {
        region: rounded([20.0, 12.0, 120.0, 52.0], 8.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(|leaf| {
        for card in cards {
            leaf.fill_rounded_rect(
                card,
                Paint::solid(WorkingColor::from_srgb_u8(200, 80, 60, 255)),
            );
        }
        leaf.backdrop_blur(backdrop);
    });
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

fn memory_once_the_last_frame_alone_is_in_flight(
    device: &Device,
    backend: &mut VulkanDrawBackend,
    target: &mut RenderTarget,
    frames: &[&ExecutionPlan],
) -> Result<MemoryInUse, VulkanTestFailure> {
    let Some((last, drawn_without_waiting)) = frames.split_last() else {
        return Ok(device.memory_in_use());
    };
    for plan in drawn_without_waiting {
        let _frame_in_flight = backend.execute_plan(target, plan)?;
    }
    device.wait_idle()?;
    let _frame_in_flight = backend.execute_plan(target, last)?;
    Ok(device.memory_in_use())
}

#[test]
fn frames_drawn_without_waiting_hold_the_same_device_memory_once_every_slot_drew_every_frame()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(160, 64)?;
    let plans = (CARDS_PER_FRAME.into_iter())
        .map(|cards| cards_over_a_backdrop(extent, cards))
        .collect::<Result<Vec<_>, _>>()?;
    with_test_device(
        |TestDevice {
             device,
             backend,
             reader,
             ..
         }| {
            let every_slot_draws_every_frame = backend.frames_in_flight() * plans.len();
            let mut held = HeldTarget::new(device, reader, extent, PRESENTED_OUTPUT, [0.0; 4])?;
            let mut cycle = plans.iter().cycle();
            let mut next_frames = || {
                (cycle.by_ref())
                    .take(every_slot_draws_every_frame)
                    .collect::<Vec<_>>()
            };
            let (warm_up, steady) = (next_frames(), next_frames());
            let warmed_up = held.draw(|target| {
                memory_once_the_last_frame_alone_is_in_flight(device, backend, target, &warm_up)
            })??;
            let finished = held.draw(|target| {
                memory_once_the_last_frame_alone_is_in_flight(device, backend, target, &steady)
            })??;
            held.retire(backend);
            assert_eq!(finished, warmed_up);
            Ok(())
        },
    )
}

fn plan_of(
    extent: PixelExtent,
    build: impl FnOnce(&mut LeafDraft),
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(build);
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

fn allocations_once_drawn(
    TestDevice {
        device, backend, ..
    }: &mut TestDevice,
    target: &mut RenderTarget,
    plan: &ExecutionPlan,
    frames: usize,
) -> Result<u64, VulkanTestFailure> {
    for _frame in 0..frames {
        let _frame_in_flight = backend.execute_plan(target, plan)?;
    }
    device.wait_idle()?;
    Ok(device.memory_in_use().allocations)
}

#[test]
fn a_surface_gives_back_the_layer_images_its_frames_no_longer_draw_into()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(64, 64)?;
    let paint = Paint::solid(WorkingColor::from_srgb_u8(200, 80, 60, 255));
    let (card, overlap) = (
        rounded([4.0, 4.0, 40.0, 40.0], 4.0)?,
        rounded([20.0, 20.0, 56.0, 56.0], 4.0)?,
    );
    let plain = plan_of(extent, |leaf| leaf.fill_rounded_rect(card, paint.clone()))?;
    let fade = Group::with_opacity(UnitInterval::new(0.5)?);
    let faded = plan_of(extent, |leaf| {
        leaf.grouped(fade, |grouped| {
            grouped.fill_rounded_rect(card, paint.clone());
            grouped.fill_rounded_rect(overlap, paint.clone());
        });
    })?;
    with_test_device(|test| {
        let every_slot = test.backend.frames_in_flight() + 1;
        let mut held = HeldTarget::new(
            &test.device,
            &test.reader,
            extent,
            PRESENTED_OUTPUT,
            [0.0; 4],
        )?;
        let plain_only =
            held.draw(|target| allocations_once_drawn(test, target, &plain, every_slot))??;
        let with_a_layer =
            held.draw(|target| allocations_once_drawn(test, target, &faded, 1))??;
        let after_the_layer =
            held.draw(|target| allocations_once_drawn(test, target, &plain, every_slot))??;
        held.retire(&mut test.backend);
        assert!(with_a_layer > plain_only, "{with_a_layer} {plain_only}");
        assert_eq!(after_the_layer, plain_only);
        Ok(())
    })
}
