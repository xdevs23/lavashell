// SPDX-License-Identifier: GPL-3.0-only
use super::InputConnectionId;
use lavashell_core::input_method::{
    Capitalization, FieldText, TextAction, TextHints, TextPurpose, TextSession,
};
use lavashell_enum_values::{FlagSet, flag_set};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputClass {
    Text {
        variation: TextVariation,
        flags: InputFlags,
    },
    Number {
        variation: NumberVariation,
        flags: NumberFlags,
    },
    Phone,
}

impl InputClass {
    #[must_use]
    pub fn is_multiline(self) -> bool {
        matches!(self, Self::Text { flags, .. } if flags.contains(InputFlag::MultiLine))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextVariation {
    Normal,
    EmailAddress,
    Uri,
    Password,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberVariation {
    Normal,
    Password,
}

flag_set!(
    pub enum InputFlag in InputFlags {
        MultiLine,
        CapSentences,
        CapWords,
        CapCharacters,
        NoSuggestions,
    }
    pub const ALL;
);

flag_set!(
    pub enum NumberFlag in NumberFlags {
        Signed,
        Decimal,
    }
    pub const ALL;
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorAction {
    Unspecified,
    NoEnterAction,
    Search,
    Done,
    Next,
    Go,
    Send,
}

impl From<TextAction> for EditorAction {
    fn from(action: TextAction) -> Self {
        match action {
            TextAction::Search => Self::Search,
            TextAction::Done => Self::Done,
            TextAction::Next => Self::Next,
            TextAction::Go => Self::Go,
            TextAction::Send => Self::Send,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorSettings {
    pub connection: InputConnectionId,
    pub class: InputClass,
    pub action: EditorAction,
    pub initial_text: Option<InitialText>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialText {
    pub text: String,
    pub utf16_selection: Range<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EditorKind {
    hints: TextHints,
    multiline: bool,
    protected: bool,
}

impl EditorKind {
    pub(crate) fn of(session: &TextSession) -> Self {
        Self {
            hints: session.hints,
            multiline: session.multiline,
            protected: matches!(session.text, FieldText::Protected),
        }
    }

    fn class(self) -> InputClass {
        let text = |variation| InputClass::Text {
            variation,
            flags: self.text_flags(),
        };
        match (self.hints.purpose, self.protected) {
            (TextPurpose::Number | TextPurpose::Phone, true) => InputClass::Number {
                variation: NumberVariation::Password,
                flags: NumberFlags::default(),
            },
            (TextPurpose::Text | TextPurpose::Email | TextPurpose::Url, true) => {
                text(TextVariation::Password)
            }
            (TextPurpose::Text, false) => text(TextVariation::Normal),
            (TextPurpose::Number, false) => InputClass::Number {
                variation: NumberVariation::Normal,
                flags: NumberFlags::all(),
            },
            (TextPurpose::Phone, false) => InputClass::Phone,
            (TextPurpose::Email, false) => text(TextVariation::EmailAddress),
            (TextPurpose::Url, false) => text(TextVariation::Uri),
        }
    }

    fn text_flags(self) -> InputFlags {
        let capitalization = match self.hints.capitalization {
            Capitalization::None => None,
            Capitalization::Sentences => Some(InputFlag::CapSentences),
            Capitalization::Words => Some(InputFlag::CapWords),
            Capitalization::Characters => Some(InputFlag::CapCharacters),
        };
        InputFlags::new(
            (capitalization.into_iter())
                .chain(self.multiline.then_some(InputFlag::MultiLine))
                .chain(self.protected.then_some(InputFlag::NoSuggestions)),
        )
    }

    fn action(self) -> EditorAction {
        match (self.hints.action, self.multiline) {
            (Some(action), _) => EditorAction::from(action),
            (None, true) => EditorAction::NoEnterAction,
            (None, false) => EditorAction::Unspecified,
        }
    }

    pub(crate) fn settings(
        self,
        connection: InputConnectionId,
        initial_text: Option<InitialText>,
    ) -> EditorSettings {
        EditorSettings {
            connection,
            class: self.class(),
            action: self.action(),
            initial_text,
        }
    }
}

#[cfg(test)]
mod tests;
