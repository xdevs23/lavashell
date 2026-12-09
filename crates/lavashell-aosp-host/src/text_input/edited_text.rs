// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::utf16::{
    PartialCharacter, Utf16Selection, forward, walk_backward,
};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditedText {
    text: String,
    bytes: Range<usize>,
    selection: Range<u32>,
    composing: Option<Range<u32>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSlice<'text> {
    pub text: &'text str,
    pub selection: Range<u32>,
    pub offset: u32,
}

impl EditedText {
    pub(crate) fn of(
        text: String,
        anchor: usize,
        cursor: usize,
        composing: Option<&Range<usize>>,
    ) -> Option<Self> {
        let Utf16Selection {
            selection,
            composing,
        } = Utf16Selection::of(&text, anchor, cursor, composing)?;
        Some(Self {
            bytes: anchor.min(cursor)..anchor.max(cursor),
            text,
            selection,
            composing,
        })
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn selection(&self) -> Range<u32> {
        self.selection.clone()
    }

    #[must_use]
    pub fn composing(&self) -> Option<Range<u32>> {
        self.composing.clone()
    }

    #[must_use]
    pub fn before_cursor(&self, units: u32) -> &str {
        let start = self.bytes.start;
        let from = walk_backward(&self.text, start, units, PartialCharacter::Excluded).byte;
        &self.text[from..start]
    }

    #[must_use]
    pub fn after_cursor(&self, units: u32) -> &str {
        let end = self.bytes.end;
        &self.text[end..forward(&self.text, end, units, PartialCharacter::Excluded)]
    }

    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        (!self.bytes.is_empty()).then(|| &self.text[self.bytes.clone()])
    }

    #[must_use]
    pub fn surrounding(&self, before: u32, after: u32) -> TextSlice<'_> {
        let walked = walk_backward(
            &self.text,
            self.bytes.start,
            before,
            PartialCharacter::Excluded,
        );
        let end = forward(
            &self.text,
            self.bytes.end,
            after,
            PartialCharacter::Excluded,
        );
        let offset = self.selection.start.min(self.selection.end) - walked.units;
        TextSlice {
            text: &self.text[walked.byte..end],
            selection: self.selection.start - offset..self.selection.end - offset,
            offset,
        }
    }

    #[must_use]
    pub fn extracted(&self) -> TextSlice<'_> {
        TextSlice {
            text: &self.text,
            selection: self.selection(),
            offset: 0,
        }
    }
}

#[cfg(test)]
mod tests;
