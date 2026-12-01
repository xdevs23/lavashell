// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use super::layout::Layout;
use crate::geometry::Rect;
use crate::window::{WINDOW, WindowRegion};

impl View {
    #[must_use]
    pub fn window_bounds(&self) -> Option<Rect> {
        let _only_a_shown_window_has_bounds = self.root_values.value(&WINDOW).get()?;
        let view = Rect::from_size(self.size);
        let inside_view = |rect: Rect| rect.intersection(view);
        (self.frame_content().and_then(inside_view)).or_else(|| inside_view(view))
    }

    fn frame_content(&self) -> Option<Rect> {
        let frame =
            (self.nodes.iter()).position(|node| node.window_region == Some(WindowRegion::Frame))?;
        self.layout.get(frame).map(Layout::content_box)
    }
}
