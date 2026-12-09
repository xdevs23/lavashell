// SPDX-License-Identifier: GPL-3.0-only
use super::{StagedBytes, TexelStaging};
use crate::error::{CountedValue, GpuDrawError};
use lavashell_draw_shaders::records::Words;
use std::num::NonZeroUsize;

const ODD_GRAYSCALE_MASKS: [(usize, usize); 3] = [(1, 1), (3, 5), (7, 11)];

#[derive(Debug, thiserror::Error)]
enum StagingTestFailure {
    #[error(transparent)]
    Staging(#[from] GpuDrawError),
    #[error("a staging test names an offset alignment of zero bytes")]
    ZeroAlignment,
}

fn staging(
    texel_bytes: usize,
    offset_alignment: usize,
) -> Result<TexelStaging, StagingTestFailure> {
    Ok(TexelStaging {
        texel_bytes,
        offset_alignment: NonZeroUsize::new(offset_alignment)
            .ok_or(StagingTestFailure::ZeroAlignment)?,
    })
}

fn mask(index: u8, (width, height): (usize, usize)) -> Vec<u8> {
    std::iter::repeat_n(index + 1, width * height).collect()
}

fn staged_mask_offsets(
    staged: &mut StagedBytes,
    mask_staging: TexelStaging,
    words_between: usize,
) -> Result<Vec<(u64, Vec<u8>)>, GpuDrawError> {
    (0_u8..)
        .zip(ODD_GRAYSCALE_MASKS)
        .map(|(index, sides)| {
            let between =
                staged.append_words(std::iter::repeat_n([0xEEEE_EEEE; 4], words_between))?;
            assert_eq!(between.len(), words_between * size_of::<Words>());
            let texels = mask(index, sides);
            Ok((staged.stage_texels(mask_staging, &texels)?, texels))
        })
        .collect()
}

#[test]
fn odd_sized_grayscale_masks_staged_back_to_back_start_at_multiples_of_the_copy_alignment()
-> Result<(), StagingTestFailure> {
    for expected in [1, 4, 12, 16, 64] {
        let alignment = staging(1, expected)?;
        for words_between in [0, 1, 3] {
            let mut staged = StagedBytes::new();
            let masks = staged_mask_offsets(&mut staged, alignment, words_between)?;
            if words_between == 0 {
                let packed: Vec<usize> = (masks.iter())
                    .scan(0, |end: &mut usize, (_, texels)| {
                        let start = end.next_multiple_of(expected);
                        *end = start + texels.len();
                        Some(start)
                    })
                    .collect();
                let offsets = (masks.iter())
                    .map(|(offset, _)| usize::try_from(*offset))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(GpuDrawError::range(CountedValue::BufferBytes))?;
                assert_eq!(offsets, packed, "{expected}");
            }
            for (offset, texels) in &masks {
                let start = usize::try_from(*offset)
                    .map_err(GpuDrawError::range(CountedValue::BufferBytes))?;
                assert_eq!(
                    start % expected,
                    0,
                    "{expected} with {words_between} words between masks: {offset}"
                );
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
-> Result<(), StagingTestFailure> {
    let texel_bytes = size_of::<[u16; 4]>();
    for expected in [8, 24, 64] {
        let alignment = staging(texel_bytes, expected)?;
        for bytes_before in [0, 1, 5, 13] {
            let mut staged = StagedBytes::new();
            let before = [0xEE].repeat(bytes_before);
            assert_eq!(staged.stage_texels(staging(1, 1)?, &before)?, 0);
            let texel = [0x3C00, 0x3800, 0x3400, 0x3C00];
            let (offset, texels) = staged.reserve_texels::<[u16; 4]>(alignment, 3)?;
            assert_eq!(texels.len(), 3);
            texels.fill(texel);
            let start =
                usize::try_from(offset).map_err(GpuDrawError::range(CountedValue::BufferBytes))?;
            assert_eq!(start % expected, 0, "{expected} after {bytes_before} bytes");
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
fn reserving_texels_of_another_size_than_the_format_fails() -> Result<(), StagingTestFailure> {
    let mut staged = StagedBytes::new();
    let refused = staged.reserve_texels::<[u16; 4]>(staging(1, 4)?, 2);
    assert!(
        matches!(
            refused,
            Err(GpuDrawError::StagedTexelLayout {
                texel_bytes: 1,
                written_bytes: 8,
            })
        ),
        "{refused:?}"
    );
    assert_eq!(staged.len(), 0);
    Ok(())
}
