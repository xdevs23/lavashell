// SPDX-License-Identifier: GPL-3.0-only
use super::{BufferGrowth, GrowingBuffer};
use crate::test_device::{DeviceTestFailure, open_test_device};

#[test]
fn a_buffer_keeps_its_size_while_it_holds_a_quarter_and_shrinks_to_the_power_of_two_below()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut buffer = GrowingBuffer::staging();
    let mut sized = |bytes| -> Result<(u64, BufferGrowth), DeviceTestFailure> {
        let (held, growth) = buffer.with_room(&device, bytes)?;
        Ok((held.size().get(), growth))
    };
    assert_eq!(sized(1000)?, (1024, BufferGrowth::Replaced));
    assert_eq!(sized(256)?, (1024, BufferGrowth::Kept));
    assert_eq!(sized(255)?, (256, BufferGrowth::Replaced));
    assert_eq!(sized(257)?, (512, BufferGrowth::Replaced));
    Ok(())
}
