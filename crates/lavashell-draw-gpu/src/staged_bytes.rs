// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{CountedValue, GpuDrawError};
use bytemuck::Pod;
use lavashell_draw::AtlasFormat;
use lavashell_draw_shaders::records::Words;
use std::num::{NonZeroU64, NonZeroUsize};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TexelStaging {
    pub texel_bytes: usize,
    pub offset_alignment: NonZeroUsize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskStaging {
    r8: TexelStaging,
    rgba8: TexelStaging,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceWrite {
    pub source_offset: u64,
    pub destination_offset: u64,
    pub size: NonZeroU64,
}

pub struct StagedBytes {
    storage: Vec<u64>,
    len: usize,
}

impl MaskStaging {
    pub fn new<E>(staging_of: impl Fn(AtlasFormat) -> Result<TexelStaging, E>) -> Result<Self, E> {
        Ok(Self {
            r8: staging_of(AtlasFormat::R8)?,
            rgba8: staging_of(AtlasFormat::Rgba8)?,
        })
    }

    #[must_use]
    pub const fn of(&self, format: AtlasFormat) -> TexelStaging {
        match format {
            AtlasFormat::R8 => self.r8,
            AtlasFormat::Rgba8 => self.rgba8,
        }
    }
}

impl StagedBytes {
    pub(crate) const fn new() -> Self {
        Self {
            storage: Vec::new(),
            len: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.storage.clear();
        self.len = 0;
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        let bytes: &[u8] = bytemuck::cast_slice(&self.storage);
        &bytes[..self.len]
    }

    pub(crate) const fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn append_words(
        &mut self,
        words: impl IntoIterator<Item = Words>,
    ) -> Result<Range<usize>, GpuDrawError> {
        let mut words = words.into_iter().peekable();
        if words.peek().is_none() {
            return Ok(self.len..self.len);
        }
        let start = (self.len.checked_next_multiple_of(size_of::<Words>())).ok_or(
            GpuDrawError::TooLarge {
                value: CountedValue::BufferBytes,
            },
        )?;
        self.extend_to(start);
        for word in words {
            let at = self.len;
            self.occupy(at..at + size_of::<Words>())
                .copy_from_slice(bytemuck::bytes_of(&word));
        }
        Ok(start..self.len)
    }

    pub(crate) fn stage_texels(
        &mut self,
        staging: TexelStaging,
        texels: &[u8],
    ) -> Result<u64, GpuDrawError> {
        let (offset, slot) = self.reserve(staging, texels.len())?;
        slot.copy_from_slice(texels);
        Ok(offset)
    }

    pub fn reserve_texels<Texel: Pod>(
        &mut self,
        staging: TexelStaging,
        count: usize,
    ) -> Result<(u64, &mut [Texel]), GpuDrawError> {
        let texel_bytes = staging.texel_bytes;
        let mismatch = GpuDrawError::StagedTexelLayout {
            texel_bytes,
            written_bytes: size_of::<Texel>(),
        };
        if size_of::<Texel>() != texel_bytes {
            return Err(mismatch);
        }
        let bytes = (count.checked_mul(texel_bytes)).ok_or(GpuDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        })?;
        let (offset, slot) = self.reserve(staging, bytes)?;
        let texels = bytemuck::try_cast_slice_mut(slot).or(Err(mismatch))?;
        Ok((offset, texels))
    }

    fn reserve(
        &mut self,
        staging: TexelStaging,
        bytes: usize,
    ) -> Result<(u64, &mut [u8]), GpuDrawError> {
        let too_large = || GpuDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        };
        let start = (self
            .len
            .checked_next_multiple_of(staging.offset_alignment.get()))
        .ok_or_else(too_large)?;
        let end = start.checked_add(bytes).ok_or_else(too_large)?;
        let offset =
            u64::try_from(start).map_err(GpuDrawError::range(CountedValue::BufferBytes))?;
        Ok((offset, self.occupy(start..end)))
    }

    fn occupy(&mut self, bytes: Range<usize>) -> &mut [u8] {
        self.extend_to(bytes.end);
        let storage: &mut [u8] = bytemuck::cast_slice_mut(&mut self.storage);
        &mut storage[bytes]
    }

    fn extend_to(&mut self, len: usize) {
        self.storage.resize(len.div_ceil(size_of::<u64>()), 0);
        self.len = len;
    }
}

#[cfg(test)]
mod tests;
