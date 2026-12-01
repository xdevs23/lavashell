// SPDX-License-Identifier: GPL-3.0-only
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "SurroundingTextParts")
)]
pub struct SurroundingText {
    #[cfg_attr(
        feature = "serde",
        serde(serialize_with = "crate::encoding::shared_str::serialize")
    )]
    text: Arc<str>,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the cursor and the anchor of a text must lie on its character boundaries")]
pub struct OffBoundary;

impl SurroundingText {
    pub fn new(text: Arc<str>, cursor: usize, anchor: usize) -> Result<Self, OffBoundary> {
        if text.is_char_boundary(cursor) && text.is_char_boundary(anchor) {
            Ok(Self {
                text,
                cursor,
                anchor,
            })
        } else {
            Err(OffBoundary)
        }
    }

    #[must_use]
    pub fn clamped(text: Arc<str>, cursor: usize, anchor: usize) -> Self {
        Self {
            cursor: text.floor_char_boundary(cursor),
            anchor: text.floor_char_boundary(anchor),
            text,
        }
    }

    #[must_use]
    pub fn at_end(text: &str) -> Self {
        Self::clamped(text.into(), text.len(), text.len())
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn shared_text(&self) -> &Arc<str> {
        &self.text
    }

    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    #[must_use]
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    #[must_use]
    pub fn before_selection(&self) -> &str {
        &self.text[..self.selection().start]
    }

    #[must_use]
    pub fn within(&self, bytes: usize) -> Self {
        if self.text.len() <= bytes {
            return self.clone();
        }
        let selection = self.selection();
        let start = if selection.len() <= bytes {
            let room = bytes - selection.len();
            let after = self.text.len() - selection.end;
            let before = (room / 2).max(room.saturating_sub(after));
            selection.start.saturating_sub(before)
        } else {
            self.cursor.saturating_sub(bytes / 2)
        };
        let start = self.text.ceil_char_boundary(start);
        let end = self.text.floor_char_boundary(start + bytes);
        let inside = |offset: usize| offset.clamp(start, end) - start;
        Self {
            text: self.text[start..end].into(),
            cursor: inside(self.cursor),
            anchor: inside(self.anchor),
        }
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "SurroundingText")]
struct SurroundingTextParts {
    #[serde(deserialize_with = "crate::encoding::shared_str::deserialize")]
    text: Arc<str>,
    cursor: usize,
    anchor: usize,
}

#[cfg(feature = "serde")]
impl TryFrom<SurroundingTextParts> for SurroundingText {
    type Error = OffBoundary;

    fn try_from(parts: SurroundingTextParts) -> Result<Self, OffBoundary> {
        Self::new(parts.text, parts.cursor, parts.anchor)
    }
}

#[cfg(test)]
mod tests;
