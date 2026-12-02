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
            staged.append(&[0xEE].repeat(words_between));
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

#[test]
fn reserved_half_float_texels_start_aligned_after_odd_bytes_and_land_where_the_copy_reads()
-> Result<(), VulkanDrawError> {
    let format = ColorFormat::R16G16B16A16Sfloat;
    for (alignment, expected) in [
        (preferring(0), 8),
        (preferring(64), 64),
        (preferring(6), 24),
    ] {
        for bytes_before in [0, 1, 5, 13] {
            let mut staged = StagedBytes::new(alignment);
            let before = [0xEE].repeat(bytes_before);
            staged.append(&before);
            let texel = [0x3C00, 0x3800, 0x3400, 0x3C00];
            let (offset, texels) = staged.reserve_texels::<[u16; 4]>(format, 3)?;
            assert_eq!(texels.len(), 3);
            texels.fill(texel);
            assert_eq!(
                offset % expected,
                0,
                "{alignment:?} after {bytes_before} bytes"
            );
            let start = usize::try_from(offset)
                .map_err(VulkanDrawError::range(crate::CountedValue::BufferBytes))?;
            let all_three = [texel; 3];
            let written: &[u8] = bytemuck::cast_slice(&all_three);
            assert_eq!(
                staged.as_bytes().get(..bytes_before),
                Some(before.as_slice())
            );
            assert!(
                staged.as_bytes()[bytes_before..start]
                    .iter()
                    .all(|byte| *byte == 0)
            );
            assert_eq!(staged.as_bytes().get(start..), Some(written));
        }
    }
    Ok(())
}

#[test]
fn reserving_texels_of_another_size_than_the_format_fails() {
    let mut staged = StagedBytes::new(BufferOffsetAlignment::REQUIRED);
    let refused = staged.reserve_texels::<[u16; 4]>(ColorFormat::R8Unorm, 2);
    assert!(
        matches!(
            refused,
            Err(VulkanDrawError::StagedTexelLayout {
                format: ColorFormat::R8Unorm
            })
        ),
        "{refused:?}"
    );
    assert_eq!(staged.len(), 0);
}
