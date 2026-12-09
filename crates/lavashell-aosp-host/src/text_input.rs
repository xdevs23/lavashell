// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod cursor_anchor;
mod edited_text;
pub(crate) mod editor_settings;
mod ime_edit;
mod input_connection;
pub(crate) mod utf16;

pub use cursor_anchor::{AnchoredSelection, ComposingText, CursorAnchor};
pub use edited_text::{EditedText, TextSlice};
pub use editor_settings::{
    EditorAction, EditorSettings, InitialText, InputClass, InputFlag, InputFlags, NumberFlag,
    NumberFlags, NumberVariation, TextVariation,
};
pub use ime_edit::{CursorUpdates, ImeEdit};
pub use input_connection::InputConnectionId;
use std::ops::Range;

pub trait InputMethodControl: Send {
    fn restart_input(&self);

    fn show_soft_input(&self);

    fn hide_soft_input(&self);

    fn update_selection(&self, selection: Range<u32>, composing: Option<Range<u32>>);

    fn update_cursor_anchor(&self, anchor: CursorAnchor);
}
