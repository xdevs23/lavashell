// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::input_method::{FieldPresses, SessionId, SurroundingText};

fn session(hints: TextHints, multiline: bool, text: FieldText) -> TextSession {
    TextSession {
        id: SessionId(1),
        presses: FieldPresses(0),
        hints,
        multiline,
        text,
        caret_rect: None,
    }
}

fn hinted(purpose: TextPurpose, capitalization: Capitalization) -> TextHints {
    TextHints {
        action: None,
        purpose,
        capitalization,
    }
}

fn settings_of(session: &TextSession) -> EditorSettings {
    EditorKind::of(session).settings(InputConnectionId::default(), None)
}

fn text(variation: TextVariation, flags: InputFlags) -> InputClass {
    InputClass::Text { variation, flags }
}

#[test]
fn each_purpose_selects_an_input_class() {
    let shown = FieldText::Surrounding(SurroundingText::at_end("x"));
    let none = InputFlags::default();
    for (purpose, class) in [
        (TextPurpose::Text, text(TextVariation::Normal, none)),
        (
            TextPurpose::Number,
            InputClass::Number {
                variation: NumberVariation::Normal,
                flags: NumberFlags::all(),
            },
        ),
        (TextPurpose::Phone, InputClass::Phone),
        (TextPurpose::Email, text(TextVariation::EmailAddress, none)),
        (TextPurpose::Url, text(TextVariation::Uri, none)),
    ] {
        let settings = settings_of(&session(
            hinted(purpose, Capitalization::None),
            false,
            shown.clone(),
        ));
        assert_eq!(settings.class, class);
    }
}

#[test]
fn a_protected_field_asks_for_a_password_without_suggestions() {
    for (purpose, class) in [
        (
            TextPurpose::Email,
            text(
                TextVariation::Password,
                InputFlags::new([InputFlag::NoSuggestions]),
            ),
        ),
        (
            TextPurpose::Phone,
            InputClass::Number {
                variation: NumberVariation::Password,
                flags: NumberFlags::default(),
            },
        ),
    ] {
        let settings = settings_of(&session(
            hinted(purpose, Capitalization::None),
            false,
            FieldText::Protected,
        ));
        assert_eq!(settings.class, class);
        assert_eq!(settings.initial_text, None);
    }
}

#[test]
fn text_flags_follow_capitalization_and_lines_only_for_text_classes() {
    for (capitalization, flag) in [
        (Capitalization::Sentences, InputFlag::CapSentences),
        (Capitalization::Words, InputFlag::CapWords),
        (Capitalization::Characters, InputFlag::CapCharacters),
    ] {
        let settings = settings_of(&session(
            hinted(TextPurpose::Text, capitalization),
            true,
            FieldText::Unknown,
        ));
        let flags = InputFlags::new([flag, InputFlag::MultiLine]);
        assert_eq!(settings.class, text(TextVariation::Normal, flags));
        assert!(settings.class.is_multiline());
    }
    let number = settings_of(&session(
        hinted(TextPurpose::Number, Capitalization::Words),
        true,
        FieldText::Unknown,
    ));
    assert!(matches!(number.class, InputClass::Number { .. }));
    assert!(!number.class.is_multiline());
}

#[test]
fn the_action_comes_from_the_hints_or_from_the_lines_of_the_field() {
    let action = |action, multiline| {
        let hints = TextHints {
            action,
            ..TextHints::default()
        };
        settings_of(&session(hints, multiline, FieldText::Unknown)).action
    };
    assert_eq!(action(None, false), EditorAction::Unspecified);
    assert_eq!(action(None, true), EditorAction::NoEnterAction);
    for (text_action, editor_action) in [
        (TextAction::Search, EditorAction::Search),
        (TextAction::Done, EditorAction::Done),
        (TextAction::Next, EditorAction::Next),
        (TextAction::Go, EditorAction::Go),
        (TextAction::Send, EditorAction::Send),
    ] {
        assert_eq!(action(Some(text_action), true), editor_action);
    }
}
