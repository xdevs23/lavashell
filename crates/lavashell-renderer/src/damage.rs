// SPDX-License-Identifier: GPL-3.0-only
use crate::bridge::pixel_rect;
use lavashell_core::prelude::Rect;
use lavashell_draw::{AffineTransform, DrawError, PixelExtent, PixelRect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageMode {
    Tracked,
    Whole,
}

pub(crate) fn repainted_pixels(
    damage: Option<Rect>,
    dp_to_output: AffineTransform,
    extent: PixelExtent,
) -> Result<Option<PixelRect>, DrawError> {
    let Some(damage) = damage else {
        return Ok(None);
    };
    let pixels = dp_to_output.transform_rect_bounds(pixel_rect(damage)?)?;
    Ok((pixels.covered_pixels()).intersect(PixelRect::from_extent(extent)))
}

pub(crate) fn pixel_count(area: Option<PixelRect>, extent: PixelExtent) -> u64 {
    (area.and_then(|area| area.pixel_range(extent))).map_or(0, |range| {
        u64::from(range.columns.end - range.columns.start)
            * u64::from(range.rows.end - range.rows.start)
    })
}
