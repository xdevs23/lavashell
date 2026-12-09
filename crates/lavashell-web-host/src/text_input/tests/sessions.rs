// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn opening_a_session_shows_its_text_in_utf16_units_and_focuses() -> TestResult {
    let mut opened = session(1, surrounding("h\u{e9}llo", 6, 1)?);
    opened.caret_rect = Some(caret_rect(10.0));
    let commands = opening_commands(opened)?;
    assert_eq!(
        commands,
        [
            TextareaCommand::SetInputAttributes(plain_attributes(false)),
            shown("h\u{e9}llo", 1, 5),
            TextareaCommand::MoveAnchorRect(caret_rect(10.0)),
            TextareaCommand::Focus,
        ]
    );
    Ok(())
}

#[test]
fn a_cursor_before_its_anchor_shows_a_backward_selection() -> TestResult {
    let commands = opening_commands(session(1, surrounding("a\u{1f600}b", 1, 5)?))?;
    assert_eq!(
        commands[1],
        TextareaCommand::SetValueAndSelection(TextareaState {
            value: "a\u{1f600}b".to_owned(),
            selection_start: 1,
            selection_end: 3,
            direction: SelectionDirection::Backward,
        })
    );
    Ok(())
}

#[test]
fn updating_the_same_session_writes_only_what_changed() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 2, 2)?))?;
    let surface = editing.surface;
    assert_eq!(
        editing
            .mirror
            .change_session(surface, Some(session(1, surrounding("ab", 2, 2)?))),
        []
    );
    let mut moved = session(1, surrounding("abc", 1, 1)?);
    moved.caret_rect = Some(caret_rect(3.0));
    moved.hints.action = Some(TextAction::Go);
    assert_eq!(
        editing.mirror.change_session(surface, Some(moved)),
        [
            TextareaCommand::SetInputAttributes(TextareaAttributes {
                enter_key_hint: Some("go"),
                ..plain_attributes(false)
            }),
            TextareaCommand::MoveAnchorRect(caret_rect(3.0)),
            shown("abc", 1, 1),
        ]
    );
    Ok(())
}

#[test]
fn a_new_session_reopens_the_textarea() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 2, 2)?))?;
    let surface = editing.surface;
    assert_eq!(
        editing
            .mirror
            .change_session(surface, Some(session(2, surrounding("ab", 2, 2)?))),
        [
            TextareaCommand::SetInputAttributes(plain_attributes(false)),
            shown("ab", 2, 2),
            TextareaCommand::Focus,
        ]
    );
    Ok(())
}

#[test]
fn ending_the_session_blurs_the_textarea_once() -> TestResult {
    let mut editing = Editing::open(session(1, FieldText::Unknown))?;
    let surface = editing.surface;
    let other = issued_surface_id(1)?;
    assert_eq!(editing.mirror.end_session_on(other), []);
    assert_eq!(editing.mirror.surface(), Some(surface));
    assert_eq!(
        editing.mirror.end_session_on(surface),
        [TextareaCommand::Blur]
    );
    assert_eq!(editing.mirror.surface(), None);
    assert_eq!(editing.mirror.end_session_on(surface), []);
    assert_eq!(
        editing
            .mirror
            .handle(TextareaEvent::Input(textarea("x", 1, 1))),
        TextareaOutcome::unhandled()
    );
    Ok(())
}

#[test]
fn a_session_on_another_surface_takes_the_textarea_over() -> TestResult {
    let mut editing = Editing::open(session(1, FieldText::Unknown))?;
    let other = issued_surface_id(1)?;
    let commands = editing
        .mirror
        .change_session(other, Some(session(1, FieldText::Unknown)));
    assert_eq!(commands.last(), Some(&TextareaCommand::Focus));
    assert_eq!(editing.mirror.surface(), Some(other));
    Ok(())
}

#[test]
fn pressing_the_same_session_again_refocuses_the_textarea() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 2, 2)?))?;
    let surface = editing.surface;
    let mut pressed = session(1, surrounding("ab", 1, 1)?);
    pressed.presses = FieldPresses(1);
    assert_eq!(
        editing
            .mirror
            .change_session(surface, Some(pressed.clone())),
        [shown("ab", 1, 1), TextareaCommand::Focus]
    );
    assert_eq!(editing.mirror.change_session(surface, Some(pressed)), []);
    Ok(())
}
