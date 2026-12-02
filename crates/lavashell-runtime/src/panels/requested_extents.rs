// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::Size;
use lavashell_core::panel::{AxisPlacement, PanelGeometry};
use lavashell_core::units::{Dp, NonNegativeDp};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RequestedExtents {
    pub(super) width: Option<Dp>,
    pub(super) height: Option<Dp>,
}

impl RequestedExtents {
    pub(crate) fn of(geometry: PanelGeometry) -> Self {
        let extent = |span: AxisPlacement<NonNegativeDp>| span.extent().map(NonNegativeDp::get);
        Self {
            width: extent(geometry.horizontal()),
            height: extent(geometry.vertical()),
        }
    }

    pub(crate) fn surface_size(self, compositor_lengths: Size) -> Size {
        Size::new(
            self.width.unwrap_or(compositor_lengths.width),
            self.height.unwrap_or(compositor_lengths.height),
        )
    }
}

#[cfg(test)]
mod tests;
