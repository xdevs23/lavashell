// SPDX-License-Identifier: GPL-3.0-only
use super::{FRAMES_IN_FLIGHT, FrameBindings, FrameSlot, FrameSlots};
use crate::blend_route::DualSourceBlending;
use crate::lavapipe::{LavapipeTestFailure, open_lavapipe_device};
use crate::packing::FrameData;
use crate::pipelines::SetLayouts;
use crate::resources::GrowingBuffer;
use lavashell_draw::{
    CornerRadii, DrawError, FramePlanner, FrameSession, Paint, PixelExtent, PixelRect, RoundedRect,
    WorkingColor,
};
use lavashell_vulkan::Device;
use std::sync::Arc;

const FRAMES: usize = 300;
const CARDS_PER_FRAME: [u32; 3] = [1, 12, 40];

fn frame_of_cards(cards: u32) -> Result<FrameData, DrawError> {
    let cards = (0..cards)
        .map(|index| {
            let x = f64::from(index % 10) * 60.0;
            let y = f64::from(index / 10) * 60.0;
            Ok(RoundedRect::new(
                PixelRect::from_origin_size(x, y, 50.0, 50.0)?,
                CornerRadii::uniform(6.0)?,
            ))
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(640, 480)?);
    draft.draw(|leaf| {
        for card in cards {
            leaf.fill_rounded_rect(
                card,
                Paint::solid(WorkingColor::from_srgb_u8(200, 80, 60, 255)),
            );
        }
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut frame = FrameData::default();
    frame.pack(&plan, DualSourceBlending::Unsupported)?;
    Ok(frame)
}

fn held_bytes(slots: &FrameSlots) -> u64 {
    let idle = slots.idle.iter().map(|(_, slot)| slot);
    let in_flight = slots.in_flight.iter().map(|(_, slot)| slot);
    (idle.chain(in_flight))
        .flat_map(|FrameSlot { buffers, .. }| {
            [
                &buffers.instances,
                &buffers.outlines,
                &buffers.paints,
                &buffers.readback,
            ]
        })
        .map(GrowingBuffer::held_bytes)
        .sum()
}

fn submit_without_waiting<'frame>(
    device: &Arc<Device>,
    sets: &SetLayouts,
    slots: &mut FrameSlots,
    frames: impl Iterator<Item = &'frame FrameData>,
) -> Result<u64, LavapipeTestFailure> {
    for frame in frames {
        let (commands, mut slot) = slots.take(device, sets)?;
        let _bindings_without_draws: FrameBindings = slot.bind(device, frame)?;
        let submitted = commands.record()?.finish()?.submit()?;
        slots.submitted(submitted, slot);
        assert!(slots.idle.len() + slots.in_flight.len() <= FRAMES_IN_FLIGHT);
    }
    Ok(held_bytes(slots))
}

#[test]
fn frames_submitted_without_waiting_hold_at_most_two_slots_whose_memory_stops_growing()
-> Result<(), LavapipeTestFailure> {
    let device = open_lavapipe_device()?;
    let sets = SetLayouts::new(&device)?;
    let frames = (CARDS_PER_FRAME.into_iter())
        .map(frame_of_cards)
        .collect::<Result<Vec<_>, _>>()?;
    let warm_up = FRAMES_IN_FLIGHT * frames.len();
    let mut slots = FrameSlots::default();
    let mut cycle = frames.iter().cycle();
    let warmed_up =
        submit_without_waiting(&device, &sets, &mut slots, cycle.by_ref().take(warm_up))?;
    let finished =
        submit_without_waiting(&device, &sets, &mut slots, cycle.take(FRAMES - warm_up))?;
    assert_eq!(finished, warmed_up);
    assert_eq!(slots.in_flight.len(), FRAMES_IN_FLIGHT);
    Ok(())
}
