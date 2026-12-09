// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_composition_shows_a_preedit_and_commits_its_result() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("", 0, 0))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionUpdate {
            data: Some("\u{304b}".to_owned()),
            textarea: textarea("\u{304b}", 1, 1),
        }),
        [TextCommand::SetPreedit(Some(Preedit::new(
            "\u{304b}".to_owned(),
            Some(3..3)
        )?))]
    );
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("\u{304b}", 1, 1))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionEnd {
            data: Some("\u{6f22}".to_owned()),
            textarea: textarea("\u{6f22}", 1, 1),
        }),
        [
            TextCommand::Commit("\u{6f22}".to_owned()),
            TextCommand::SetPreedit(None),
        ]
    );
    assert_eq!(
        editing.edits(TextareaEvent::Input(textarea("\u{6f22}!", 2, 2))),
        [TextCommand::Commit("!".to_owned())]
    );
    Ok(())
}

#[test]
fn the_preedit_caret_counts_utf16_units_from_the_composition_start() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("a", 1, 1)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("a", 1, 1))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionUpdate {
            data: Some("\u{1f600}x".to_owned()),
            textarea: textarea("a\u{1f600}x", 3, 3),
        }),
        [TextCommand::SetPreedit(Some(Preedit::new(
            "\u{1f600}x".to_owned(),
            Some(4..4)
        )?))]
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionUpdate {
            data: Some("\u{1f600}x".to_owned()),
            textarea: textarea("a\u{1f600}x", 9, 9),
        }),
        [TextCommand::SetPreedit(Some(Preedit::new(
            "\u{1f600}x".to_owned(),
            Some(5..5)
        )?))]
    );
    Ok(())
}

#[test]
fn a_composition_over_a_selection_replaces_it() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("abc", 2, 1)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("abc", 1, 2))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionEnd {
            data: Some("\u{3042}".to_owned()),
            textarea: textarea("a\u{3042}c", 2, 2),
        }),
        [
            TextCommand::Commit("\u{3042}".to_owned()),
            TextCommand::SetPreedit(None),
        ]
    );
    Ok(())
}

#[test]
fn a_composition_typed_before_it_started_is_committed_first() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("x", 1, 1))),
        [TextCommand::Commit("x".to_owned())]
    );
    Ok(())
}

#[test]
fn a_cancelled_composition_only_clears_the_preedit() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("ab", 2, 2)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("ab", 2, 2))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionEnd {
            data: Some(String::new()),
            textarea: textarea("ab", 2, 2),
        }),
        [TextCommand::SetPreedit(None)]
    );
    Ok(())
}

#[test]
fn missing_composition_data_ignores_updates_and_recovers_committed_text_on_end() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("a", 1, 1)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("a", 1, 1))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionUpdate {
            data: None,
            textarea: textarea("a\u{304b}", 2, 2),
        }),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionEnd {
            data: None,
            textarea: textarea("a\u{6f22}", 2, 2),
        }),
        [
            TextCommand::SetPreedit(None),
            TextCommand::Commit("\u{6f22}".to_owned()),
        ]
    );
    Ok(())
}

#[test]
fn a_result_differing_from_the_textarea_is_corrected_after_committing() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("", 0, 0))),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionEnd {
            data: Some("\u{3042}".to_owned()),
            textarea: textarea("\u{3042} ", 2, 2),
        }),
        [
            TextCommand::Commit("\u{3042}".to_owned()),
            TextCommand::SetPreedit(None),
            TextCommand::Commit(" ".to_owned()),
        ]
    );
    Ok(())
}

#[test]
fn the_field_text_is_not_written_while_composing() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    let surface = editing.surface;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionStart(textarea("", 0, 0))),
        []
    );
    assert_eq!(
        editing
            .mirror
            .change_session(surface, Some(session(1, surrounding("z", 1, 1)?))),
        []
    );
    Ok(())
}

#[test]
fn an_end_without_a_start_is_read_as_typing() -> TestResult {
    let mut editing = Editing::open(session(1, surrounding("", 0, 0)?))?;
    assert_eq!(
        editing.edits(TextareaEvent::CompositionUpdate {
            data: Some("q".to_owned()),
            textarea: textarea("q", 1, 1),
        }),
        []
    );
    assert_eq!(
        editing.edits(TextareaEvent::CompositionEnd {
            data: Some("q".to_owned()),
            textarea: textarea("q", 1, 1),
        }),
        [TextCommand::Commit("q".to_owned())]
    );
    Ok(())
}
