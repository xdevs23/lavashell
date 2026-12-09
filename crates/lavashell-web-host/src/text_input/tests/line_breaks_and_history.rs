// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn before_input(text_session: TextSession, input_type: InputType) -> TestResult<TextareaOutcome> {
    let mut editing = Editing::open(text_session)?;
    Ok(editing
        .mirror
        .handle(TextareaEvent::BeforeInput(input_type)))
}

fn prevented(edits: Vec<TextCommand>) -> TestResult<TextareaOutcome> {
    let surface = issued_surface_id(0)?;
    Ok(TextareaOutcome {
        edits: (!edits.is_empty()).then_some((surface, edits)),
        textarea: Vec::new(),
        default_action: DefaultAction::Prevent,
    })
}

#[test]
fn a_line_break_in_a_single_line_field_runs_its_action() -> TestResult {
    let mut sending = session(1, FieldText::Unknown);
    sending.hints.action = Some(TextAction::Send);
    for input_type in [InputType::InsertLineBreak, InputType::InsertParagraph] {
        assert_eq!(
            before_input(sending.clone(), input_type)?,
            prevented(vec![TextCommand::Action(TextAction::Send)])?
        );
    }
    Ok(())
}

#[test]
fn a_line_break_in_a_multiline_field_or_without_action_presses_enter() -> TestResult {
    let mut multiline = session(1, FieldText::Unknown);
    multiline.hints.action = Some(TextAction::Send);
    multiline.multiline = true;
    let enter = || prevented(vec![TextCommand::Key(Key::Enter)]);
    assert_eq!(
        before_input(multiline, InputType::InsertParagraph)?,
        enter()?
    );
    assert_eq!(
        before_input(session(1, FieldText::Unknown), InputType::InsertLineBreak)?,
        enter()?
    );
    Ok(())
}

#[test]
fn the_textarea_history_is_never_applied() -> TestResult {
    for input_type in [InputType::HistoryUndo, InputType::HistoryRedo] {
        assert_eq!(
            before_input(session(1, surrounding("a", 1, 1)?), input_type)?,
            prevented(Vec::new())?
        );
    }
    Ok(())
}
