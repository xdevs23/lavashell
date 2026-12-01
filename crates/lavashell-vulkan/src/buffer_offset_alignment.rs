// SPDX-License-Identifier: GPL-3.0-only
use crate::{ColorFormat, CopyError};
use ash::vk;
use std::num::NonZeroU64;

// https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#VUID-vkCmdCopyBufferToImage-commandBuffer-07737
const QUEUE_INDEPENDENT_OFFSET_BYTES: u64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferOffsetAlignment {
    optimal: Option<NonZeroU64>,
}

impl BufferOffsetAlignment {
    pub const REQUIRED: Self = Self { optimal: None };

    #[must_use]
    pub fn preferred_by(limits: &vk::PhysicalDeviceLimits) -> Self {
        Self {
            optimal: NonZeroU64::new(limits.optimal_buffer_copy_offset_alignment),
        }
    }

    pub fn for_format(self, format: ColorFormat) -> Result<NonZeroU64, CopyError> {
        let texel_bytes = format.texel_bytes();
        let required = NonZeroU64::new(QUEUE_INDEPENDENT_OFFSET_BYTES)
            .zip(NonZeroU64::new(u64::from(texel_bytes)))
            .and_then(|(queue, texel)| least_common_multiple(queue, texel));
        let preferred = match self.optimal {
            Some(optimal) => required.and_then(|required| least_common_multiple(required, optimal)),
            None => required,
        };
        preferred.ok_or(CopyError::AlignmentOutOfRange {
            texel_bytes,
            optimal: self.optimal,
        })
    }
}

fn greatest_common_divisor(left: NonZeroU64, right: NonZeroU64) -> NonZeroU64 {
    let (mut divisor, mut remainder) = (left, right.get());
    while let Some(next) = NonZeroU64::new(remainder) {
        (divisor, remainder) = (next, divisor.get() % next);
    }
    divisor
}

fn least_common_multiple(left: NonZeroU64, right: NonZeroU64) -> Option<NonZeroU64> {
    (left.get() / greatest_common_divisor(left, right))
        .checked_mul(right.get())
        .and_then(NonZeroU64::new)
}

#[cfg(test)]
mod tests;
