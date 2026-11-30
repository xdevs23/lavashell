// SPDX-License-Identifier: GPL-3.0-only
use super::{DeviceAtlasHost, device_local};
use crate::test_device::{DeviceTestFailure, open_test_device};
use lavashell_draw::{FramesInFlight, GlyphAtlasHost};

#[test]
fn the_atlas_host_offers_the_image_limit_and_at_most_the_device_local_memory_of_the_device()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut host = DeviceAtlasHost::of(&device)?;
    host.start_frame(&device, FramesInFlight::default())?;
    let physical = device.physical_device();
    let device_local_bytes: u64 = (physical.memory_properties().memory_heaps_as_slice().iter())
        .filter(|heap| device_local(heap))
        .map(|heap| heap.size)
        .sum();
    assert_eq!(
        host.largest_image_side(),
        physical.properties().limits.max_image_dimension2_d
    );
    assert!(
        (host.spare_memory_bytes()).is_none_or(|spare| spare <= device_local_bytes),
        "{:?} of {device_local_bytes}",
        host.spare_memory_bytes()
    );
    Ok(())
}

#[test]
fn the_atlas_host_reads_a_spare_memory_budget_each_frame_exactly_when_the_device_reports_one()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut host = DeviceAtlasHost::of(&device)?;
    let reported = device.physical_device().memory_budget()?;
    for _frame in 0..2 {
        host.start_frame(&device, FramesInFlight::default())?;
        assert_eq!(host.spare_memory_bytes().is_some(), reported.is_some());
    }
    Ok(())
}
