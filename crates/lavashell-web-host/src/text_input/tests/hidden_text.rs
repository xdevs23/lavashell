// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_protected_field_is_concealed_and_shown_empty() -> TestResult {
    let commands = opening_commands(session(1, FieldText::Protected))?;
    assert_eq!(
        commands,
        [
            TextareaCommand::SetInputAttributes(plain_attributes(true)),
            shown("", 0, 0),
            TextareaCommand::Focus,
        ]
    );
    Ok(())
}

#[test]
fn typed_text_is_committed_and_the_textarea_emptied_again() -> TestResult {
    let mut editing = Editing::open(session(1, FieldText::Unknown))?;
    let outcome = editing
        .mirror
        .handle(TextareaEvent::Input(textarea("x", 1, 1)));
    assert_eq!(
        outcome,
        TextareaOutcome {
            edits: Some((editing.surface, vec![TextCommand::Commit("x".to_owned())])),
            textarea: vec![shown("", 0, 0)],
            default_action: DefaultAction::Run,
        }
    );
    assert_eq!(editing.edits(TextareaEvent::Input(textarea("", 0, 0))), []);
    Ok(())
}

#[test]
fn deleting_presses_the_deletion_keys_instead_of_the_textarea() -> TestResult {
    let mut editing = Editing::open(session(1, FieldText::Protected))?;
    let surface = editing.surface;
    let deleted = |commands| TextareaOutcome {
        edits: Some((surface, commands)),
        textarea: Vec::new(),
        default_action: DefaultAction::Prevent,
    };
    assert_eq!(
        editing
            .mirror
            .handle(TextareaEvent::BeforeInput(InputType::DeleteContentBackward)),
        deleted(vec![TextCommand::DeleteBackward])
    );
    assert_eq!(
        editing
            .mirror
            .handle(TextareaEvent::BeforeInput(InputType::DeleteContentForward)),
        deleted(vec![TextCommand::Key(Key::Delete)])
    );
    Ok(())
}

#[test]
fn a_composition_commits_its_result_once_and_empties_the_textarea() -> TestResult {
    let mut editing = Editing::open(session(1, FieldText::Unknown))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("", 0, 0))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionUpdate {
            data: Some("\u{3042}".to_owned()),
            textarea: textarea("\u{3042}", 1, 1),
        }),
        [TextCommand::SetPreedit(Some(Preedit::new(
            "\u{3042}".to_owned(),
            Some(3..3)
        )?))]
    );
    let ended = editing.mirror.handle(TextareaEvent::CompositionEnd {
        data: Some("\u{3042}".to_owned()),
        textarea: textarea("\u{3042}", 1, 1),
    });
    assert_eq!(
        ended,
        TextareaOutcome {
            edits: Some((
                editing.surface,
                vec![
                    TextCommand::Commit("\u{3042}".to_owned()),
                    TextCommand::SetPreedit(None),
                ]
            )),
            textarea: vec![shown("", 0, 0)],
            default_action: DefaultAction::Run,
        }
    );
    Ok(())
}

#[test]
fn missing_composition_end_data_commits_unknown_field_text_and_empties_textarea() -> TestResult {
    let mut editing = Editing::open(session(1, FieldText::Unknown))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("", 0, 0))),
        []
    );
    let ended = editing.mirror.handle(TextareaEvent::CompositionEnd {
        data: None,
        textarea: textarea("\u{6f22}", 1, 1),
    });
    assert_eq!(
        ended,
        TextareaOutcome {
            edits: Some((
                editing.surface,
                vec![
                    TextCommand::SetPreedit(None),
                    TextCommand::Commit("\u{6f22}".to_owned()),
                ]
            )),
            textarea: vec![shown("", 0, 0)],
            default_action: DefaultAction::Run,
        }
    );
    Ok(())
}
