// SPDX-License-Identifier: GPL-3.0-only
use super::InstanceSpace;
use crate::test_device::{DeviceTestFailure, open_test_device};
use std::sync::Arc;

#[test]
fn released_blocks_are_reused_by_the_first_hole_that_fits_and_shrink_the_space_at_its_end() {
    let mut space = InstanceSpace::new();
    let [first, second, third] = [2, 3, 4].map(|blocks| space.allocate(blocks));
    assert_eq!([first, second, third], [0, 2, 5]);
    space.release(second..second + 3);
    assert_eq!(space.allocate(2), second);
    let after_the_third = space.allocate(2);
    assert_eq!(after_the_third, third + 4);
    space.release(third..third + 4);
    assert_eq!(space.end(), after_the_third + 2);
    space.release(after_the_third..after_the_third + 2);
    assert_eq!(space.end(), second + 2);
}

#[test]
fn committed_frames_of_alternating_demand_keep_the_buffer_reserved_for_the_largest_frame()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut space = InstanceSpace::new();
    let mut buffers = Vec::new();
    for bytes in [4000, 100].repeat(4) {
        space.start_frame();
        let reserved = space.reserve(&device, bytes)?;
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
