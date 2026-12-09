// SPDX-License-Identifier: GPL-3.0-only
use super::stage_words;
use crate::error::{CountedValue, GpuDrawError};
use crate::staged_bytes::{StagedBytes, TexelStaging};
use lavashell_draw_shaders::records::Words;
use std::num::NonZeroUsize;

const ODD_GLYPH_MASK_BYTES_AND_WORD_SOURCE: [(usize, u64); 4] =
    [(1, 16), (13, 16), (247, 256), (255, 256)];

const WORDS: [Words; 3] = [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]];

fn staged_glyph_mask(mask_bytes: usize) -> Result<(StagedBytes, Vec<u8>), GpuDrawError> {
    let mut staged = StagedBytes::new();
    let mask = [0xEE].repeat(mask_bytes);
    let byte_texels = TexelStaging {
        texel_bytes: 1,
        offset_alignment: NonZeroUsize::MIN,
    };
    let width =
        u32::try_from(mask_bytes).map_err(GpuDrawError::range(CountedValue::BufferBytes))?;
    let staged_mask = staged.stage_texels(byte_texels, [width, 1], &mask)?;
    assert_eq!(staged_mask.offset, 0);
    Ok((staged, mask))
}

fn assert_words_copy_from_after_the_glyph_mask(
    mask_bytes: usize,
    word_source: u64,
) -> Result<(), GpuDrawError> {
    let (mut staged, mask) = staged_glyph_mask(mask_bytes)?;
    let mut writes = Vec::new();
    stage_words(&mut staged, &mut writes, 5, WORDS)?;
    let copies: Vec<(u64, u64, u64)> = (writes.iter())
        .map(|copy| (copy.source_offset, copy.destination_offset, copy.size.get()))
        .collect();
    assert_eq!(copies, [(word_source, 80, 48)], "{mask_bytes} mask bytes");
    let source =
        usize::try_from(word_source).map_err(GpuDrawError::range(CountedValue::BufferBytes))?;
    let bytes = staged.as_bytes();
    assert_eq!(bytes.get(..mask_bytes), Some(mask.as_slice()));
    assert!(bytes[mask_bytes..source].iter().all(|byte| *byte == 0));
    assert_eq!(bytes.get(source..), Some(bytemuck::cast_slice(&WORDS)));
    Ok(())
}

#[test]
fn words_staged_after_an_odd_sized_glyph_mask_copy_from_a_word_aligned_offset()
-> Result<(), GpuDrawError> {
    for (mask_bytes, word_source) in ODD_GLYPH_MASK_BYTES_AND_WORD_SOURCE {
        assert_words_copy_from_after_the_glyph_mask(mask_bytes, word_source)?;
    }
    Ok(())
}

#[test]
fn words_staged_after_a_glyph_mask_ending_on_a_word_boundary_copy_from_its_end()
-> Result<(), GpuDrawError> {
    assert_words_copy_from_after_the_glyph_mask(16, 16)
}

#[test]
fn staging_no_words_after_an_odd_sized_glyph_mask_adds_no_copy_and_no_padding()
-> Result<(), GpuDrawError> {
    let (mut staged, mask) = staged_glyph_mask(13)?;
    let mut writes = Vec::new();
    stage_words(&mut staged, &mut writes, 0, std::iter::empty())?;
    assert!(writes.is_empty(), "{writes:?}");
    assert_eq!(staged.as_bytes(), mask.as_slice());
    Ok(())
}
