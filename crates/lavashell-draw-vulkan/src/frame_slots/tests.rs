// SPDX-License-Identifier: GPL-3.0-only
use super::{FRAMES_IN_FLIGHT, FrameSlots};
use crate::pipelines::SetLayouts;
use crate::test_device::{DeviceTestFailure, open_test_device};
use std::sync::Arc;

#[test]
fn every_frame_draws_in_the_least_recently_used_slot_even_when_the_device_finished_every_earlier_frame()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let sets = SetLayouts::new(&device)?;
    let mut slots = FrameSlots::default();
    let mut staged = Vec::new();
    for _frame in 0..2 * FRAMES_IN_FLIGHT {
        slots.reclaim_finished()?;
        let (commands, mut slot) = slots.take(&device, &sets)?;
        staged.push(slot.stage(&device, &[0; 4])?);
        let submitted = commands.record()?.finish()?.submit()?;
        slots.submitted(submitted, slot);
        device.wait_idle()?;
    }
    let (first_round, second_round) = staged.split_at(FRAMES_IN_FLIGHT);
    for (index, buffer) in first_round.iter().enumerate() {
        let earlier = &first_round[..index];
        assert!(!earlier.iter().any(|other| Arc::ptr_eq(other, buffer)));
    }
    for (first, second) in first_round.iter().zip(second_round) {
        assert!(Arc::ptr_eq(first, second));
    }
    Ok(())
}
