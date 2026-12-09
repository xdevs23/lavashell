// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn typing_after_an_emoji_commits_only_the_typed_text() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("a\u{1f600}b", 5, 5)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("a\u{1f600}cb", 4, 4))),
        [TextCommand::Commit("c".to_owned())]
    );
    Ok(())
}

#[test]
fn typing_over_a_selection_replaces_it() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("hello", 5, 0)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("J", 1, 1))),
        [TextCommand::Commit("J".to_owned())]
    );
    Ok(())
}

#[test]
fn a_deletion_selects_the_removed_text_and_commits_nothing_in_its_place() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("a\u{1f600}", 5, 5)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("a", 1, 1))),
        [
            TextCommand::SetSelection {
                cursor: 5,
                anchor: 1
            },
            TextCommand::Commit(String::new()),
        ]
    );
    Ok(())
}

#[test]
fn a_pasted_text_that_leaves_the_caret_elsewhere_moves_it_after_committing() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 1, 1)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("axyb", 0, 0))),
        [
            TextCommand::Commit("xy".to_owned()),
            TextCommand::SetSelection {
                cursor: 0,
                anchor: 0
            },
        ]
    );
    Ok(())
}

#[test]
fn a_selection_change_maps_utf16_units_to_byte_offsets() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("a\u{1f600}b", 0, 0)?))?;
    let backward = TextareaState {
        direction: SelectionDirection::Backward,
        ..textarea("a\u{1f600}b", 1, 3)
    };
    assert_eq!(
        editing.edits(TextareaEvent::SelectionChange(backward)),
        [TextCommand::SetSelection {
            cursor: 1,
            anchor: 5
        }]
    );
    assert_eq!(
        editing.edits(TextareaEvent::SelectionChange(textarea(
            "a\u{1f600}b",
            4,
            4
        ))),
        [TextCommand::SetSelection {
            cursor: 6,
            anchor: 6
        }]
    );
    Ok(())
}

#[test]
fn a_selection_inside_a_surrogate_pair_falls_before_the_pair() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("a\u{1f600}b", 0, 0)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::SelectionChange(textarea(
            "a\u{1f600}b",
            2,
            2
        ))),
        [TextCommand::SetSelection {
            cursor: 1,
            anchor: 1
        }]
    );
    Ok(())
}

#[test]
fn a_repeated_selection_reports_nothing() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 1, 1)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::SelectionChange(textarea("ab", 1, 1))),
        []
    );
    Ok(())
}

#[test]
fn deleting_known_text_lets_the_textarea_delete() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 1, 1)?))?;
    for input_type in [
        InputType::DeleteContentBackward,
        InputType::DeleteContentForward,
    ] {
        assert_eq!(
            editing
                .mirror
                .handle(TextareaEvent::BeforeInput(input_type)),
            TextareaOutcome::unhandled()
        );
    }
    Ok(())
}

#[test]
fn a_late_echo_of_earlier_typing_leaves_the_faster_textarea_alone() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    let surface = editing.surface;
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("a", 1, 1))),
        [TextCommand::Commit("a".to_owned())]
    );
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("ab", 2, 2))),
        [TextCommand::Commit("b".to_owned())]
    );
    let mut echo = |text, at| -> TestResult<Vec<TextareaCommand>> {
        let echoed = session(1, surrounding(text, at, at)?);
        Ok(editing.mirror.change_session(surface, Some(echoed)))
    };
    assert_eq!(echo("a", 1)?, []);
    assert_eq!(echo("ab", 2)?, []);
    assert_eq!(echo("a", 1)?, [shown("a", 1, 1)]);
    Ok(())
}

#[test]
fn a_rejected_edit_reported_as_the_text_before_it_cannot_be_told_from_a_late_echo() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    let surface = editing.surface;
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("x", 1, 1))),
        [TextCommand::Commit("x".to_owned())]
    );
    let unchanged = session(1, surrounding("", 0, 0)?);
    assert_eq!(editing.mirror.change_session(surface, Some(unchanged)), []);
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("x1", 2, 2))),
        [TextCommand::Commit("1".to_owned())]
    );
    let accepted = session(1, surrounding("1", 1, 1)?);
    assert_eq!(
        editing.mirror.change_session(surface, Some(accepted)),
        [shown("1", 1, 1)]
    );
    Ok(())
}
