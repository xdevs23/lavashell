// SPDX-License-Identifier: GPL-3.0-only
use crate::window_rect::WindowRect;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposingText {
    pub start: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchoredSelection {
    pub selection: Range<u32>,
    pub composing: Option<ComposingText>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CursorAnchor {
    pub caret: WindowRect,
    pub selection: Option<AnchoredSelection>,
}
