// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::view::Cursor;
use lavashell_core::window::ResizeEdge;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemPointerIcon {
    Arrow,
    Hand,
    Text,
    HorizontalDoubleArrow,
    VerticalDoubleArrow,
    TopLeftDiagonalDoubleArrow,
    TopRightDiagonalDoubleArrow,
}

impl From<Cursor> for SystemPointerIcon {
    fn from(cursor: Cursor) -> Self {
        match cursor {
            Cursor::Default => Self::Arrow,
            Cursor::Pointer => Self::Hand,
            Cursor::Text => Self::Text,
            Cursor::Resize(ResizeEdge::Left | ResizeEdge::Right) => Self::HorizontalDoubleArrow,
            Cursor::Resize(ResizeEdge::Top | ResizeEdge::Bottom) => Self::VerticalDoubleArrow,
            Cursor::Resize(ResizeEdge::TopLeft | ResizeEdge::BottomRight) => {
                Self::TopLeftDiagonalDoubleArrow
            }
            Cursor::Resize(ResizeEdge::TopRight | ResizeEdge::BottomLeft) => {
                Self::TopRightDiagonalDoubleArrow
            }
        }
    }
}
