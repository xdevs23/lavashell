// SPDX-License-Identifier: GPL-3.0-only
use super::{BufferGrowth, GrowingBuffer, SetPool};
use crate::error::VulkanDrawError;
use crate::pipelines::SetLayouts;
use crate::test_device::{DeviceTestFailure, open_test_device};
use lavashell_vulkan::{DescriptorSet, Device};
use std::sync::Arc;

fn sizes_after_uses(
    device: &Arc<Device>,
    buffer: &mut GrowingBuffer,
    uses: impl IntoIterator<Item = usize>,
) -> Result<Vec<(u64, BufferGrowth)>, DeviceTestFailure> {
    uses.into_iter()
        .map(|bytes| {
            let (held, growth) = buffer.with_room(device, bytes)?;
            Ok((held.size().get(), growth))
        })
        .collect()
}

#[test]
fn a_buffer_keeps_its_size_while_it_holds_a_quarter_and_shrinks_to_the_power_of_two_below()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut buffer = GrowingBuffer::staging();
    let sizes = sizes_after_uses(&device, &mut buffer, [1000, 256, 255, 257])?;
    assert_eq!(
        sizes,
        [
            (1024, BufferGrowth::Replaced),
            (1024, BufferGrowth::Kept),
            (256, BufferGrowth::Replaced),
            (512, BufferGrowth::Replaced),
        ]
    );
    Ok(())
}

#[test]
fn a_never_shrinking_buffer_keeps_the_size_of_its_largest_use_through_alternating_uses()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut buffer = GrowingBuffer::storage_written_by_copies().never_shrinking();
    let sizes = sizes_after_uses(&device, &mut buffer, [4000, 0, 100, 4000, 1, 255])?;
    assert_eq!(
        sizes,
        [
            (4096, BufferGrowth::Replaced),
            (4096, BufferGrowth::Kept),
            (4096, BufferGrowth::Kept),
            (4096, BufferGrowth::Kept),
            (4096, BufferGrowth::Kept),
            (4096, BufferGrowth::Kept),
        ]
    );
    Ok(())
}

#[test]
fn a_never_shrinking_buffer_grows_to_the_power_of_two_holding_a_larger_use()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut buffer = GrowingBuffer::storage_written_by_copies().never_shrinking();
    let sizes = sizes_after_uses(&device, &mut buffer, [4000, 100, 4097, 100, 20_000])?;
    assert_eq!(
        sizes,
        [
            (4096, BufferGrowth::Replaced),
            (4096, BufferGrowth::Kept),
            (8192, BufferGrowth::Replaced),
            (8192, BufferGrowth::Kept),
            (32768, BufferGrowth::Replaced),
        ]
    );
    Ok(())
}

#[test]
fn reserving_no_sets_creates_no_pool_and_allocates_nothing() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let layouts = SetLayouts::new(&device)?;
    let mut pool = SetPool::new(Arc::clone(&layouts.textures));
    let refused = pool.reserve(0)?.allocate().err();
    assert!(pool.pool.is_none());
    assert!(
        matches!(refused, Some(VulkanDrawError::UnreservedDescriptorSet)),
        "{refused:?}"
    );
    Ok(())
}

#[test]
fn a_reservation_allocates_exactly_the_sets_it_reserved_from_a_pool_kept_until_more_are_needed()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let layouts = SetLayouts::new(&device)?;
    let mut pool = SetPool::new(Arc::clone(&layouts.textures));
    let mut reserved = pool.reserve(3)?;
    let allocated: Vec<DescriptorSet> = (0..3)
        .map(|_| reserved.allocate())
        .collect::<Result<_, _>>()?;
    let beyond = reserved.allocate().err();
    assert!(
        matches!(beyond, Some(VulkanDrawError::UnreservedDescriptorSet)),
        "{beyond:?}"
    );
    drop(allocated);
    let capacity = |pool: &SetPool| pool.pool.as_ref().map(|(_, capacity)| capacity.get());
    assert_eq!(capacity(&pool), Some(4));
    let kept = pool.pool.as_ref().map(|(kept, _)| Arc::clone(kept));
    let within_capacity = pool.reserve(4)?;
    assert!(
        (within_capacity.unallocated.as_ref())
            .zip(kept.as_ref())
            .is_some_and(|((pool, _), kept)| Arc::ptr_eq(pool, kept))
    );
    drop(pool.reserve(5)?);
    assert_eq!(capacity(&pool), Some(8));
    Ok(())
}
