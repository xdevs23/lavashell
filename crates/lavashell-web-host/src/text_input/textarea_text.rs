// SPDX-License-Identifier: GPL-3.0-only
use super::TextareaCommand;
use lavashell_core::input_method::utf16::{clamped_byte_at, utf16_length};
use lavashell_core::input_method::{ExpectedText, FieldText, Preedit, TextCommand};
use lavashell_enum_values::enum_with_values;
use std::ops::Range;
use std::str::FromStr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextareaState {
    pub value: String,
    pub selection_start: u32,
    pub selection_end: u32,
    pub direction: SelectionDirection,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SelectionDirection {
        Forward,
        Backward,
        Undetermined,
    }

    pub const ALL;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the selection direction {0:?} is not a known direction")]
pub struct UnknownSelectionDirection(pub String);

// https://html.spec.whatwg.org/commit-snapshots/ef7f351cd9e0e3e7810efd1f096bfa99d085a7ba/#set-the-selection-direction
impl SelectionDirection {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Backward => "backward",
            Self::Undetermined => "none",
        }
    }
}

impl FromStr for SelectionDirection {
    type Err = UnknownSelectionDirection;

    fn from_str(name: &str) -> Result<Self, UnknownSelectionDirection> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.as_str() == name)
            .ok_or_else(|| UnknownSelectionDirection(name.to_owned()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShownText {
    value: String,
    anchor: usize,
    focus: usize,
}

impl ShownText {
    pub(crate) fn of_field(text: &FieldText) -> Option<Self> {
        match text {
            FieldText::Surrounding(surrounding) => Some(Self {
                value: surrounding.text().to_owned(),
                anchor: surrounding.anchor(),
                focus: surrounding.cursor(),
            }),
            FieldText::Protected | FieldText::Unknown => None,
        }
    }

    pub(crate) fn of_textarea(textarea: TextareaState) -> Self {
        let start = clamped_byte_at(&textarea.value, textarea.selection_start);
        let end = clamped_byte_at(&textarea.value, textarea.selection_end).max(start);
        let (anchor, focus) = match textarea.direction {
            SelectionDirection::Backward => (end, start),
            SelectionDirection::Forward | SelectionDirection::Undetermined => (start, end),
        };
        Self {
            value: textarea.value,
            anchor,
            focus,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    pub(crate) fn into_value(self) -> String {
        self.value
    }

    pub(crate) fn show(&self) -> Option<TextareaCommand> {
        let units = |byte: usize| utf16_length(&self.value[..byte]);
        let (anchor, focus) = (units(self.anchor)?, units(self.focus)?);
        let direction = if focus < anchor {
            SelectionDirection::Backward
        } else {
            SelectionDirection::Forward
        };
        Some(TextareaCommand::SetValueAndSelection(TextareaState {
            value: self.value.clone(),
            selection_start: anchor.min(focus),
            selection_end: anchor.max(focus),
            direction,
        }))
    }

    pub(crate) fn expected(&self) -> ExpectedText {
        ExpectedText {
            text: self.value.clone(),
            cursor: self.focus,
            anchor: self.anchor,
        }
    }

    pub(crate) fn edits_into(&self, typed: &Self) -> Vec<(TextCommand, Self)> {
        if self.value == typed.value {
            return (self.selection_command() != typed.selection_command())
                .then(|| (typed.selection_command(), typed.clone()))
                .into_iter()
                .collect();
        }
        let (start, replaced_end, inserted_end) = changed_span(&self.value, &typed.value);
        let replaced = Self {
            value: self.value.clone(),
            anchor: start,
            focus: replaced_end,
        };
        let inserted = Self {
            value: typed.value.clone(),
            anchor: inserted_end,
            focus: inserted_end,
        };
        let commit = TextCommand::Commit(typed.value[start..inserted_end].to_owned());
        let moved = (inserted.selection_command() != typed.selection_command())
            .then(|| (typed.selection_command(), typed.clone()));
        let selection = (self.selected() != replaced.selected())
            .then(|| (replaced.selection_command(), replaced));
        selection
            .into_iter()
            .chain([(commit, inserted)])
            .chain(moved)
            .collect()
    }

    pub(crate) fn preedit(&self, composed: &str, typed: &Self) -> Option<Preedit> {
        let start = utf16_length(&self.value[..self.selected().start])?;
        let caret_units = utf16_length(&typed.value[..typed.focus])?
            .saturating_sub(start)
            .min(utf16_length(composed)?);
        let caret = clamped_byte_at(composed, caret_units);
        Preedit::new(composed.to_owned(), Some(caret..caret)).ok()
    }

    pub(crate) fn committing(&self, composed: &str) -> Self {
        let selected = self.selected();
        let caret = selected.start + composed.len();
        let mut value = self.value.clone();
        value.replace_range(selected, composed);
        Self {
            value,
            anchor: caret,
            focus: caret,
        }
    }

    fn selected(&self) -> Range<usize> {
        self.anchor.min(self.focus)..self.anchor.max(self.focus)
    }

    fn selection_command(&self) -> TextCommand {
        TextCommand::SetSelection {
            cursor: self.focus,
            anchor: self.anchor,
        }
    }
}

fn changed_span(before: &str, after: &str) -> (usize, usize, usize) {
    let prefix: usize = (before.chars().zip(after.chars()))
        .take_while(|(earlier, later)| earlier == later)
        .map(|(earlier, _)| earlier.len_utf8())
        .sum();
    let suffix: usize = (before[prefix..].chars().rev())
        .zip(after[prefix..].chars().rev())
        .take_while(|(earlier, later)| earlier == later)
        .map(|(earlier, _)| earlier.len_utf8())
        .sum();
    (prefix, before.len() - suffix, after.len() - suffix)
}
