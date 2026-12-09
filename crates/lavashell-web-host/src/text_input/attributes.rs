// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::{Capitalization, TextAction, TextHints, TextPurpose};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextareaAttributes {
    pub input_mode: &'static str,
    pub enter_key_hint: Option<&'static str>,
    pub autocapitalize: &'static str,
    pub spellcheck: bool,
    pub multiline: bool,
    pub concealed: bool,
}

impl TextareaAttributes {
    pub(crate) fn of(hints: TextHints, multiline: bool, concealed: bool) -> Self {
        Self {
            input_mode: input_mode(hints.purpose),
            enter_key_hint: hints.action.map(enter_key_hint),
            autocapitalize: autocapitalize(hints.capitalization),
            spellcheck: !concealed && allows_spellcheck(hints.purpose),
            multiline,
            concealed,
        }
    }

    #[must_use]
    pub const fn autocorrect(self) -> Option<&'static str> {
        if self.spellcheck { None } else { Some("off") }
    }
}

fn allows_spellcheck(purpose: TextPurpose) -> bool {
    match purpose {
        TextPurpose::Text => true,
        TextPurpose::Number | TextPurpose::Phone | TextPurpose::Email | TextPurpose::Url => false,
    }
}

// https://html.spec.whatwg.org/commit-snapshots/ef7f351cd9e0e3e7810efd1f096bfa99d085a7ba/#input-modalities:-the-inputmode-attribute
fn input_mode(purpose: TextPurpose) -> &'static str {
    match purpose {
        TextPurpose::Text => "text",
        TextPurpose::Number => "decimal",
        TextPurpose::Phone => "tel",
        TextPurpose::Email => "email",
        TextPurpose::Url => "url",
    }
}

// https://html.spec.whatwg.org/commit-snapshots/ef7f351cd9e0e3e7810efd1f096bfa99d085a7ba/#input-modalities:-the-enterkeyhint-attribute
fn enter_key_hint(action: TextAction) -> &'static str {
    match action {
        TextAction::Search => "search",
        TextAction::Done => "done",
        TextAction::Next => "next",
        TextAction::Go => "go",
        TextAction::Send => "send",
    }
}

// https://html.spec.whatwg.org/commit-snapshots/ef7f351cd9e0e3e7810efd1f096bfa99d085a7ba/#autocapitalization
fn autocapitalize(capitalization: Capitalization) -> &'static str {
    match capitalization {
        Capitalization::None => "none",
        Capitalization::Sentences => "sentences",
        Capitalization::Words => "words",
        Capitalization::Characters => "characters",
    }
}
