// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{CountedValue, VulkanDrawError};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{DrawError, PixelRect, narrow_f64_to_f32};

pub(crate) type Words = [u32; 4];

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct InstanceRecord {
    pub(crate) quad: [f32; 4],
    pub(crate) clip_bounds: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) shape: [u32; 4],
    pub(crate) clips: [u32; 4],
    pub(crate) paint: [u32; 4],
    pub(crate) paint_x: [f32; 4],
    pub(crate) paint_y: [f32; 4],
    pub(crate) placement: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct PlacementRecord {
    pub(crate) offset: [i32; 4],
    pub(crate) clips: [u32; 4],
    pub(crate) clip_bounds: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct DrawConstants {
    pub(crate) viewport: [f32; 2],
    pub(crate) blend: u32,
    pub(crate) layer_offset_alignment: u32,
    pub(crate) layer_offset: [i32; 2],
    pub(crate) layer_valid_min: [i32; 2],
    pub(crate) layer_valid_max: [i32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct BlurConstants {
    pub(crate) source_offset: [i32; 2],
    pub(crate) source_size: [i32; 2],
    pub(crate) valid_min: [i32; 2],
    pub(crate) valid_max: [i32; 2],
    pub(crate) edge: u32,
    pub(crate) first_weight: u32,
    pub(crate) radius: u32,
    pub(crate) size_alignment: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct LevelConstants {
    pub(crate) source_offset: [u32; 2],
    pub(crate) source_size: [u32; 2],
    pub(crate) destination_offset: [u32; 2],
    pub(crate) destination_size: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct EncodeConstants {
    pub(crate) working_to_output: [[f32; 4]; 3],
    pub(crate) code_steps: [f32; 2],
    pub(crate) transfer: u32,
    pub(crate) channels: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct DecodeConstants {
    pub(crate) clear: [f32; 4],
    pub(crate) output_to_working: [[f32; 4]; 3],
    pub(crate) transfer: u32,
    pub(crate) alignment_padding: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct CountedRecordHeader {
    pub(crate) bounds: [f32; 4],
    pub(crate) count: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct OutlinePieceRecord {
    pub(crate) rows_side_x: [f32; 4],
    pub(crate) tail: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct ShadowRecord {
    pub(crate) x_row: [f32; 4],
    pub(crate) y_row: [f32; 4],
    pub(crate) caster: [f32; 4],
    pub(crate) upper_corners: [f32; 4],
    pub(crate) lower_corners: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct FieldHeaderRecord {
    pub(crate) counts: [u32; 4],
    pub(crate) grid_blend: [f32; 4],
    pub(crate) area: [u32; 4],
    pub(crate) levels: [f32; 4],
    pub(crate) x_row: [f32; 4],
    pub(crate) y_row: [f32; 4],
    pub(crate) extent: [f32; 4],
    pub(crate) bounds: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct FieldMemberRecord {
    pub(crate) reach: [f32; 4],
    pub(crate) kind: [u32; 4],
    pub(crate) area: [u32; 4],
    pub(crate) shape: [f32; 4],
    pub(crate) radii: [f32; 4],
    pub(crate) hole: [f32; 4],
    pub(crate) hole_radii: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GradientHeader {
    pub(crate) codes: [u32; 4],
    pub(crate) stops: [u32; 4],
    pub(crate) first: [f32; 4],
    pub(crate) second: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct ProgramCallRecord {
    pub(crate) local_x: [f32; 4],
    pub(crate) local_y: [f32; 4],
    pub(crate) data: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GradientStopRecord {
    pub(crate) coordinates: [f32; 4],
    pub(crate) premultiplied: [f32; 4],
    pub(crate) position: [f32; 4],
}

pub(crate) const fn words_of<Record>() -> usize {
    size_of::<Record>() / size_of::<Words>()
}

pub(crate) const BLOCK_WORDS: usize = words_of::<InstanceRecord>();

pub(crate) fn word_index(length: usize) -> Result<u32, VulkanDrawError> {
    u32::try_from(length).map_err(VulkanDrawError::range(CountedValue::FrameDataWords))
}

#[derive(Debug, Default)]
pub(crate) struct WordSpace {
    at: usize,
    words: Vec<Words>,
}

impl WordSpace {
    pub(crate) fn restart(&mut self, at: usize) {
        self.at = at;
        self.words.clear();
    }

    pub(crate) fn as_slice(&self) -> &[Words] {
        &self.words
    }

    pub(crate) const fn at(&self) -> usize {
        self.at
    }

    pub(crate) const fn end(&self) -> usize {
        self.at + self.words.len()
    }

    pub(crate) fn next(&self) -> Result<u32, VulkanDrawError> {
        word_index(self.end())
    }

    pub(crate) fn extend(
        &mut self,
        words: impl IntoIterator<Item = Words>,
    ) -> Result<u32, VulkanDrawError> {
        let at = self.next()?;
        self.words.extend(words);
        Ok(at)
    }

    pub(crate) fn push<Record: Pod>(&mut self, record: &Record) -> Result<u32, VulkanDrawError> {
        self.extend(words_of_record(record))
    }

    pub(crate) fn extend_record_body(&mut self, words: impl IntoIterator<Item = Words>) {
        self.words.extend(words);
    }

    pub(crate) fn push_record_body<Record: Pod>(&mut self, record: &Record) {
        self.extend_record_body(words_of_record(record));
    }

    pub(crate) fn push_bytes(&mut self, bytes: &[u8]) -> Result<u32, VulkanDrawError> {
        self.extend(bytes.chunks(size_of::<Words>()).map(|chunk| {
            let mut padded = [0_u8; size_of::<Words>()];
            padded[..chunk.len()].copy_from_slice(chunk);
            bytemuck::cast::<_, Words>(padded)
        }))
    }
}

fn words_of_record<Record: Pod>(record: &Record) -> impl Iterator<Item = Words> + '_ {
    bytemuck::cast_slice(std::slice::from_ref(record))
        .iter()
        .copied()
}

pub(crate) fn floats(values: [f64; 4]) -> Result<[f32; 4], DrawError> {
    let [a, b, c, d] = values;
    Ok([
        narrow_f64_to_f32(a)?,
        narrow_f64_to_f32(b)?,
        narrow_f64_to_f32(c)?,
        narrow_f64_to_f32(d)?,
    ])
}

pub(crate) fn rect_edges(rect: PixelRect) -> [f64; 4] {
    [rect.min_x(), rect.min_y(), rect.max_x(), rect.max_y()]
}
