// SPDX-License-Identifier: GPL-3.0-only
use crate::overlay::{AnchorCanvas, CssRect, CssSize, FixedContainingBlock};
use lavashell_core::geometry::Rect;

#[must_use]
pub fn place_input_anchor(
    caret: Rect,
    canvas: AnchorCanvas,
    viewport: Option<CssSize>,
    container: FixedContainingBlock,
) -> Option<CssRect> {
    let (caret_x, caret_y, caret_width, caret_height) = (
        caret.x.get(),
        caret.y.get(),
        caret.width.get(),
        caret.height.get(),
    );
    if ![caret_x, caret_y, caret_width, caret_height]
        .into_iter()
        .all(f64::is_finite)
    {
        return None;
    }
    let content_size = canvas.content_size();
    let content_bounds = canvas.content_bounds();
    let local_width = caret_width.clamp(0.0, content_size.width());
    let local_height = caret_height.clamp(0.0, content_size.height());
    let local_x = caret_x.clamp(0.0, (content_size.width() - local_width).max(0.0));
    let local_y = caret_y.clamp(0.0, (content_size.height() - local_height).max(0.0));
    let local = CssRect::new(local_x, local_y, local_width, local_height)?;
    let mapped = canvas.map_content_rect(local)?;
    let (viewport_x, viewport_width) = clamp_viewport_axis(
        mapped.x(),
        mapped.width(),
        content_bounds.x(),
        content_bounds.width(),
        viewport.map(CssSize::width),
    );
    let (viewport_y, viewport_height) = clamp_viewport_axis(
        mapped.y(),
        mapped.height(),
        content_bounds.y(),
        content_bounds.height(),
        viewport.map(CssSize::height),
    );
    let clamped = CssRect::new(viewport_x, viewport_y, viewport_width, viewport_height)?;
    container.localize_viewport_rect(clamped)
}

fn clamp_viewport_axis(
    position: f64,
    length: f64,
    canvas_start: f64,
    canvas_length: f64,
    viewport_length: Option<f64>,
) -> (f64, f64) {
    let valid_viewport = viewport_length.filter(|value| *value > 0.0);
    let max_in_canvas = canvas_length.max(1.0);
    let max_length = match valid_viewport {
        Some(viewport) => max_in_canvas.min(viewport),
        None => max_in_canvas,
    };
    let min_length = 1.0_f64.min(max_length);
    let clamped_length = length.max(min_length).min(max_length);
    let mut clamped_position = position.clamp(
        canvas_start,
        (canvas_start + canvas_length - clamped_length).max(canvas_start),
    );
    if let Some(viewport) = valid_viewport {
        clamped_position = clamped_position.clamp(0.0, (viewport - clamped_length).max(0.0));
    }
    (clamped_position, clamped_length)
}
