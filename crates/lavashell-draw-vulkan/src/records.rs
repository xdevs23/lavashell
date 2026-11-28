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
pub(crate) struct GradientHeader {
    pub(crate) codes: [u32; 4],
    pub(crate) stops: [u32; 4],
    pub(crate) first: [f32; 4],
    pub(crate) second: [f32; 4],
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

pub(crate) fn word_index(length: usize) -> Result<u32, VulkanDrawError> {
    u32::try_from(length).map_err(VulkanDrawError::range(CountedValue::FrameDataWords))
}

pub(crate) fn push_record<Record: Pod>(
    words: &mut Vec<Words>,
    record: &Record,
) -> Result<u32, VulkanDrawError> {
    let at = word_index(words.len())?;
    words.extend_from_slice(bytemuck::cast_slice(std::slice::from_ref(record)));
    Ok(at)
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
