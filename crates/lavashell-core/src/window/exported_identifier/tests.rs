// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::window::{WindowRequestQueue, WindowState};

#[test]
fn an_identifier_names_the_windowing_system_before_the_handle()
-> Result<(), ExportedIdentifierRefusal> {
    let identifier = ExportedWindowIdentifier::wayland("e8f1-42")?;
    assert_eq!(identifier.as_str(), "wayland:e8f1-42");
    assert_eq!(identifier.to_string(), "wayland:e8f1-42");
    Ok(())
}

#[test]
fn a_handle_may_contain_the_separator_after_the_windowing_system()
-> Result<(), ExportedIdentifierRefusal> {
    let identifier = ExportedWindowIdentifier::wayland("e8f1:42")?;
    assert_eq!(identifier.as_str(), "wayland:e8f1:42");
    Ok(())
}

#[test]
fn an_identifier_needs_a_handle() {
    assert_eq!(
        ExportedWindowIdentifier::wayland(""),
        Err(ExportedIdentifierRefusal::EmptyHandle)
    );
}

#[test]
fn a_handle_with_a_blank_or_control_character_names_no_window() {
    for (handle, refused) in [
        (" ", ' '),
        ("e8f1 42", ' '),
        ("e8f1\t", '\t'),
        ("e8f1\n42", '\n'),
        ("\0e8f1", '\0'),
        ("e8f1\u{7f}", '\u{7f}'),
        ("e8f1\u{a0}", '\u{a0}'),
    ] {
        assert_eq!(
            ExportedWindowIdentifier::wayland(handle),
            Err(ExportedIdentifierRefusal::BlankOrControlCharacter(refused))
        );
    }
}

#[test]
fn a_handle_shows_the_identifier_its_window_was_exported_under()
-> Result<(), ExportedIdentifierRefusal> {
    let queue = WindowRequestQueue::default();
    let unexported = queue.handle(WindowState::default(), None);
    let identifier = ExportedWindowIdentifier::wayland("e8f1-42")?;
    let exported = queue.handle(WindowState::default(), Some(identifier.clone()));
    assert_eq!(unexported.exported_identifier(), None);
    assert_eq!(exported.exported_identifier(), Some(&identifier));
    assert_ne!(unexported, exported);
    Ok(())
}

#[test]
fn a_handle_of_a_lost_or_closed_window_shows_no_identifier() -> Result<(), ExportedIdentifierRefusal>
{
    let queue = WindowRequestQueue::default();
    let identifier = ExportedWindowIdentifier::wayland("e8f1-42")?;
    let handle = queue.handle(WindowState::default(), Some(identifier));
    drop(queue);
    assert_eq!(handle.exported_identifier(), None);
    Ok(())
}
