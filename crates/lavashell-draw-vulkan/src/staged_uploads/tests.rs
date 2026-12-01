// SPDX-License-Identifier: GPL-3.0-only
use super::StagedBytes;
use crate::error::VulkanDrawError;
use ash::vk;
use lavashell_vulkan::{BufferOffsetAlignment, ColorFormat};

const ODD_GRAYSCALE_MASKS: [(usize, usize); 3] = [(1, 1), (3, 5), (7, 11)];

fn preferring(optimal: u64) -> BufferOffsetAlignment {
    BufferOffsetAlignment::preferred_by(&vk::PhysicalDeviceLimits {
        optimal_buffer_copy_offset_alignment: optimal,
        ..vk::PhysicalDeviceLimits::default()
    })
}

fn mask(index: u8, (width, height): (usize, usize)) -> Vec<u8> {
    std::iter::repeat_n(index + 1, width * height).collect()
}

fn staged_mask_offsets(
    staged: &mut StagedBytes,
    words_between: usize,
) -> Result<Vec<(u64, Vec<u8>)>, VulkanDrawError> {
    (0_u8..)
        .zip(ODD_GRAYSCALE_MASKS)
        .map(|(index, sides)| {
            staged.extend(std::iter::repeat_n(0xEE, words_between));
            let texels = mask(index, sides);
            Ok((staged.stage_texels(ColorFormat::R8Unorm, &texels)?, texels))
        })
        .collect()
}

#[test]
fn odd_sized_grayscale_masks_staged_back_to_back_start_at_multiples_of_the_copy_alignment()
-> Result<(), VulkanDrawError> {
    let alignments = [
        (BufferOffsetAlignment::REQUIRED, 4),
        (preferring(0), 4),
        (preferring(1), 4),
        (preferring(16), 16),
        (preferring(64), 64),
        (preferring(6), 12),
    ];
    for (alignment, expected) in alignments {
        for words_between in [0, 1, 3] {
            let mut staged = StagedBytes::new(alignment);
            let masks = staged_mask_offsets(&mut staged, words_between)?;
            for (offset, texels) in &masks {
                assert_eq!(
                    offset % expected,
                    0,
                    "{alignment:?} with {words_between} bytes between masks: {offset}"
                );
                let start = usize::try_from(*offset)
                    .map_err(VulkanDrawError::range(crate::CountedValue::BufferBytes))?;
                assert_eq!(
                    staged.as_bytes().get(start..start + texels.len()),
                    Some(texels.as_slice())
                );
            }
        }
    }
    Ok(())
}
