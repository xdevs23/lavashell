// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestResult;
use lavashell_core::input_method::{FieldPresses, FieldText, SessionId, TextHints};
use lavashell_test_fixtures::issued_surface_id;

fn session(id: u64) -> TextSession {
    TextSession {
        id: SessionId(id),
        presses: FieldPresses::default(),
        hints: TextHints::default(),
        multiline: false,
        text: FieldText::Unknown,
        caret_rect: None,
    }
}

fn request(surface: SurfaceId, session: Option<TextSession>) -> TextInputRequest {
    TextInputRequest { surface, session }
}

#[test]
fn a_session_is_published_once_and_again_only_when_it_changes() -> TestResult {
    let first = issued_surface_id(1)?;
    let second = issued_surface_id(2)?;
    let mut published = PublishedTextSessions::default();
    assert_eq!(published.changes([(first, None), (second, None)]), []);
    let opened = [(first, Some(session(1))), (second, None)];
    assert_eq!(
        published.changes(opened.clone()),
        [request(first, Some(session(1)))]
    );
    assert_eq!(published.changes(opened), []);
    let changed = [(first, Some(session(2))), (second, Some(session(1)))];
    assert_eq!(
        published.changes(changed),
        [
            request(first, Some(session(2))),
            request(second, Some(session(1)))
        ]
    );
    assert_eq!(
        published.changes([(first, None), (second, Some(session(1)))]),
        [request(first, None)]
    );
    Ok(())
}

#[test]
fn a_surface_that_is_gone_is_forgotten_without_a_request() -> TestResult {
    let first = issued_surface_id(1)?;
    let mut published = PublishedTextSessions::default();
    let _opened = published.changes([(first, Some(session(1)))]);
    assert_eq!(published.changes([]), []);
    assert_eq!(
        published.changes([(first, Some(session(1)))]),
        [request(first, Some(session(1)))]
    );
    Ok(())
}
