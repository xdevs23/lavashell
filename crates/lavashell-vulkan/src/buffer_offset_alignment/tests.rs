// SPDX-License-Identifier: GPL-3.0-only
use super::BufferOffsetAlignment;
use crate::{ColorFormat, CopyError};
use ash::vk;

fn preferring(optimal: u64) -> BufferOffsetAlignment {
    BufferOffsetAlignment::preferred_by(&vk::PhysicalDeviceLimits {
        optimal_buffer_copy_offset_alignment: optimal,
        ..vk::PhysicalDeviceLimits::default()
    })
}

fn bytes(alignment: Result<std::num::NonZeroU64, CopyError>) -> Option<u64> {
    alignment.ok().map(std::num::NonZeroU64::get)
}

#[test]
fn a_required_offset_is_a_multiple_of_four_and_of_one_texel() {
    let required = |format| bytes(BufferOffsetAlignment::REQUIRED.for_format(format));
    assert_eq!(required(ColorFormat::R8Unorm), Some(4));
    assert_eq!(required(ColorFormat::R8G8B8A8Unorm), Some(4));
    assert_eq!(required(ColorFormat::R16G16B16A16Sfloat), Some(8));
    assert_eq!(required(ColorFormat::R32G32B32A32Sfloat), Some(16));
}

#[test]
fn a_preferred_offset_is_the_least_multiple_of_four_one_texel_and_the_optimal_alignment() {
    assert_eq!(
        bytes(preferring(64).for_format(ColorFormat::R8Unorm)),
        Some(64)
    );
    assert_eq!(
        bytes(preferring(1).for_format(ColorFormat::R8Unorm)),
        Some(4)
    );
    assert_eq!(
        bytes(preferring(6).for_format(ColorFormat::R8Unorm)),
        Some(12)
    );
    assert_eq!(
        bytes(preferring(6).for_format(ColorFormat::R16G16B16A16Sfloat)),
        Some(24)
    );
    assert_eq!(
        bytes(preferring(3).for_format(ColorFormat::R32G32B32A32Sfloat)),
        Some(48)
    );
}

#[test]
fn a_device_without_an_optimal_alignment_is_held_only_to_the_required_one() {
    for format in ColorFormat::ALL {
        assert_eq!(
            bytes(preferring(0).for_format(format)),
            bytes(BufferOffsetAlignment::REQUIRED.for_format(format)),
        );
    }
}

#[test]
fn an_optimal_alignment_whose_multiple_leaves_the_offset_range_is_refused() {
    let odd_and_largest = u64::MAX;
    assert!(matches!(
        preferring(odd_and_largest).for_format(ColorFormat::R8Unorm),
        Err(CopyError::AlignmentOutOfRange {
            texel_bytes: 1,
            optimal: Some(optimal),
        }) if optimal.get() == odd_and_largest
    ));
}
