// SPDX-License-Identifier: GPL-3.0-only
use super::{BufferGrowth, GrowingBuffer, SetPool};
use crate::error::VulkanDrawError;
use crate::pipelines::SetLayouts;
use crate::test_device::{DeviceTestFailure, open_test_device};
use lavashell_vulkan::DescriptorSet;
use std::sync::Arc;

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
