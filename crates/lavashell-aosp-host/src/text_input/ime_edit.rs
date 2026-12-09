// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::TextAction;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorUpdates {
    pub immediate: bool,
    pub monitor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEdit {
    CommitText { text: String, new_cursor: i32 },
    SetComposingText { text: String, new_cursor: i32 },
    SetComposingRegion(Range<u32>),
    FinishComposingText,
    DeleteSurrounding { before: u32, after: u32 },
    DeleteSurroundingInCodePoints { before: u32, after: u32 },
    SetSelection(Range<u32>),
    PerformEditorAction(TextAction),
    BeginBatchEdit,
    EndBatchEdit,
    RequestCursorUpdates(CursorUpdates),
}
