// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_input_types_needing_a_host_decision_are_read() {
    let read = |name: &str| name.parse::<InputType>();
    assert_eq!(read("insertLineBreak"), Ok(InputType::InsertLineBreak));
    assert_eq!(read("insertParagraph"), Ok(InputType::InsertParagraph));
    assert_eq!(
        read("deleteContentBackward"),
        Ok(InputType::DeleteContentBackward)
    );
    assert_eq!(
        read("deleteContentForward"),
        Ok(InputType::DeleteContentForward)
    );
    assert_eq!(read("historyUndo"), Ok(InputType::HistoryUndo));
    assert_eq!(read("historyRedo"), Ok(InputType::HistoryRedo));
    assert_eq!(
        read("insertText"),
        Err(UnhandledInputType("insertText".to_owned()))
    );
}

#[test]
fn the_selection_directions_are_read() {
    let read = |name: &str| name.parse::<SelectionDirection>();
    assert_eq!(read("forward"), Ok(SelectionDirection::Forward));
    assert_eq!(read("backward"), Ok(SelectionDirection::Backward));
    assert_eq!(read("none"), Ok(SelectionDirection::Undetermined));
    for direction in SelectionDirection::ALL {
        assert_eq!(read(direction.as_str()), Ok(direction));
    }
    assert_eq!(
        read("sideways"),
        Err(UnknownSelectionDirection("sideways".to_owned()))
    );
}

#[test]
fn concealed_attributes_mark_protected_fields() {
    let hints = TextHints {
        action: Some(TextAction::Done),
        purpose: TextPurpose::Text,
        capitalization: Capitalization::None,
    };
    let concealed = TextareaAttributes::of(hints, false, true);
    assert_eq!(
        concealed,
        TextareaAttributes {
            input_mode: "text",
            enter_key_hint: Some("done"),
            autocapitalize: "none",
            spellcheck: false,
            multiline: false,
            concealed: true,
        }
    );
    assert_eq!(concealed.autocorrect(), Some("off"));
    let plain = TextareaAttributes::of(hints, false, false);
    assert!(!plain.concealed);
    assert!(plain.spellcheck);
    assert_eq!(plain.autocorrect(), None);
}

#[test]
fn the_hints_choose_the_virtual_keyboard_attributes() {
    let hints = TextHints {
        action: Some(TextAction::Send),
        purpose: TextPurpose::Email,
        capitalization: Capitalization::Words,
    };
    let email = TextareaAttributes::of(hints, true, false);
    assert_eq!(
        email,
        TextareaAttributes {
            input_mode: "email",
            enter_key_hint: Some("send"),
            autocapitalize: "words",
            spellcheck: false,
            multiline: true,
            concealed: false,
        }
    );
    assert_eq!(email.autocorrect(), Some("off"));
    let purposes = [
        (TextPurpose::Text, "text", true, None),
        (TextPurpose::Number, "decimal", false, Some("off")),
        (TextPurpose::Phone, "tel", false, Some("off")),
        (TextPurpose::Email, "email", false, Some("off")),
        (TextPurpose::Url, "url", false, Some("off")),
    ];
    for (purpose, input_mode, spellcheck, autocorrect) in purposes {
        let hints = TextHints {
            purpose,
            ..TextHints::default()
        };
        let attributes = TextareaAttributes::of(hints, false, false);
        assert_eq!(attributes.input_mode, input_mode);
        assert_eq!(attributes.spellcheck, spellcheck);
        assert_eq!(attributes.autocorrect(), autocorrect);
        let concealed = TextareaAttributes::of(hints, false, true);
        assert!(!concealed.spellcheck);
        assert_eq!(concealed.autocorrect(), Some("off"));
    }
    let hints_of_actions = [
        (TextAction::Search, "search"),
        (TextAction::Done, "done"),
        (TextAction::Next, "next"),
        (TextAction::Go, "go"),
        (TextAction::Send, "send"),
    ];
    for (action, hint) in hints_of_actions {
        let hints = TextHints {
            action: Some(action),
            ..TextHints::default()
        };
        assert_eq!(
            TextareaAttributes::of(hints, false, false).enter_key_hint,
            Some(hint)
        );
    }
    let capitalizations = [
        (Capitalization::None, "none"),
        (Capitalization::Sentences, "sentences"),
        (Capitalization::Words, "words"),
        (Capitalization::Characters, "characters"),
    ];
    for (capitalization, autocapitalize) in capitalizations {
        let hints = TextHints {
            capitalization,
            ..TextHints::default()
        };
        assert_eq!(
            TextareaAttributes::of(hints, false, false).autocapitalize,
            autocapitalize
        );
    }
}
