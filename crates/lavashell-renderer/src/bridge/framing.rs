// SPDX-License-Identifier: GPL-3.0-only
#[cfg(test)]
mod tests;

use super::pixel_rect;
use lavashell_core::prelude::Rect;
use lavashell_draw::{DrawError, PixelRect};

#[derive(Debug, PartialEq)]
pub(super) struct VisiblePart {
    pub source: PixelRect,
    pub destination: PixelRect,
}

pub(super) fn visible_part(
    destination: Rect,
    frame: Rect,
    (width, height): (u32, u32),
) -> Result<Option<VisiblePart>, DrawError> {
    let placed = frame.translated(destination.origin());
    let Some(visible) = destination.intersection(placed) else {
        return Ok(None);
    };
    let [width, height] = [f64::from(width), f64::from(height)];
    let [pixels_per_dp_x, pixels_per_dp_y] =
        [width / frame.width.get(), height / frame.height.get()];
    let source = PixelRect::from_origin_size(
        (visible.x - placed.x).get() * pixels_per_dp_x,
        (visible.y - placed.y).get() * pixels_per_dp_y,
        visible.width.get() * pixels_per_dp_x,
        visible.height.get() * pixels_per_dp_y,
    )?;
    let image = PixelRect::from_origin_size(0.0, 0.0, width, height)?;
    let destination = pixel_rect(visible)?;
    Ok((source.intersect(image)).map(|source| VisiblePart {
        source,
        destination,
    }))
}
