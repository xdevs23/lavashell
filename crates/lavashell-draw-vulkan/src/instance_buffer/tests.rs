// SPDX-License-Identifier: GPL-3.0-only
use super::{device_instance_space, reserve_space};
use crate::test_device::{DeviceTestFailure, open_test_device};
use std::sync::Arc;

#[test]
fn committed_frames_of_alternating_demand_keep_the_buffer_reserved_for_the_largest_frame()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut space = device_instance_space();
    let mut buffers = Vec::new();
    for bytes in [4000, 100].repeat(4) {
        space.start_frame();
        let reserved = reserve_space(&mut space, &device, bytes)?;
        assert!(reserved.carried_from.is_none());
        buffers.push(reserved.buffer);
        space.commit_frame();
    }
    let sizes: Vec<_> = buffers.iter().map(|buffer| buffer.size().get()).collect();
    assert_eq!(sizes, [4096; 8]);
    assert!(
        (buffers.iter().zip(buffers.iter().skip(1)))
            .all(|(earlier, later)| Arc::ptr_eq(earlier, later))
    );
    Ok(())
}
