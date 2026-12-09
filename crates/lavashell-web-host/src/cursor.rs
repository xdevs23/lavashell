// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::view::Cursor;
use lavashell_core::window::ResizeEdge;

// https://www.w3.org/TR/2026/WD-css-ui-4-20260120/#cursor
pub(crate) fn css_cursor(cursor: Cursor) -> &'static str {
    match cursor {
        Cursor::Default => "default",
        Cursor::Pointer => "pointer",
        Cursor::Text => "text",
        Cursor::Resize(ResizeEdge::Left | ResizeEdge::Right) => "ew-resize",
        Cursor::Resize(ResizeEdge::Top | ResizeEdge::Bottom) => "ns-resize",
        Cursor::Resize(ResizeEdge::TopLeft | ResizeEdge::BottomRight) => "nwse-resize",
        Cursor::Resize(ResizeEdge::TopRight | ResizeEdge::BottomLeft) => "nesw-resize",
    }
}

#[cfg(test)]
mod tests;
