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
    assert_eq!(
        read("sideways"),
        Err(UnknownSelectionDirection("sideways".to_owned()))
    );
}

#[test]
fn the_hints_choose_the_virtual_keyboard_attributes() {
    let hints = TextHints {
        action: Some(TextAction::Send),
        purpose: TextPurpose::Email,
        capitalization: Capitalization::Words,
    };
    assert_eq!(
        TextareaAttributes::of(hints, true, false),
        TextareaAttributes {
            input_mode: "email",
            enter_key_hint: Some("send"),
            autocapitalize: "words",
            multiline: true,
            concealed: false,
        }
    );
    let modes = [
        (TextPurpose::Text, "text"),
        (TextPurpose::Number, "decimal"),
        (TextPurpose::Phone, "tel"),
        (TextPurpose::Email, "email"),
        (TextPurpose::Url, "url"),
    ];
    for (purpose, input_mode) in modes {
        let hints = TextHints {
            purpose,
            ..TextHints::default()
        };
        assert_eq!(
            TextareaAttributes::of(hints, false, false).input_mode,
            input_mode
        );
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
