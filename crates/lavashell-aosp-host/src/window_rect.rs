// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::input::ShownSurface;
use lavashell_core::geometry::{Point, Rect, ScaledViewport};
use lavashell_core::units::Px;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowRect {
    pub left: Px,
    pub top: Px,
    pub right: Px,
    pub bottom: Px,
}

impl ShownSurface {
    pub(crate) fn window_rect(self, rect: Rect) -> WindowRect {
        let ScaledViewport { viewport, scale } = self.scaled_viewport;
        let (left, top) = scale.to_output_point(viewport, Point::new(rect.x, rect.y));
        let (right, bottom) = scale.to_output_point(
            viewport,
            Point::new(rect.x + rect.width, rect.y + rect.height),
        );
        WindowRect {
            left,
            top,
            right,
            bottom,
        }
    }
}

#[cfg(test)]
mod tests;
