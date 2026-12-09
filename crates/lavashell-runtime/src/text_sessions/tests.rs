// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestResult;
use lavashell_core::input_method::{FieldPresses, FieldText, TextHints};
use lavashell_core::view::ViewKey;
use lavashell_test_fixtures::issued_surface_id;

fn session(id: u64, presses: u64) -> TextSession {
    TextSession {
        id: SessionId(id),
        presses: FieldPresses(presses),
        hints: TextHints::default(),
        multiline: false,
        text: FieldText::Unknown,
        caret_rect: None,
    }
}

fn from(source: &ViewKey, id: u64, presses: u64) -> SourcedSession {
    SourcedSession {
        source: SessionSource::View(source.clone()),
        session: session(id, presses),
    }
}

fn request(surface: SurfaceId, session: Option<TextSession>) -> TextInputRequest {
    TextInputRequest { surface, session }
}

#[test]
fn a_session_is_published_once_and_again_only_when_it_changes() -> TestResult {
    let (first, second) = (issued_surface_id(1)?, issued_surface_id(2)?);
    let view = ViewKey::default();
    let mut published = PublishedTextSessions::default();
    assert_eq!(published.changes([(first, None), (second, None)]), []);
    assert_eq!(
        published.changes([(first, Some(from(&view, 1, 0))), (second, None)]),
        [request(first, Some(session(1, 0)))]
    );
    assert_eq!(
        published.changes([(first, Some(from(&view, 1, 0))), (second, None)]),
        []
    );
    assert_eq!(
        published.changes([(first, Some(from(&view, 1, 1))), (second, None)]),
        [request(first, Some(session(1, 1)))]
    );
    assert_eq!(
        published.changes([(first, None), (second, None)]),
        [request(first, None)]
    );
    Ok(())
}

#[test]
fn every_new_session_of_any_view_gets_a_number_no_earlier_session_had() -> TestResult {
    let surface = issued_surface_id(1)?;
    let (host, guest) = (ViewKey::default(), ViewKey::default());
    let mut published = PublishedTextSessions::default();
    let mut numbers = Vec::new();
    for sourced in [
        Some(from(&host, 1, 0)),
        Some(from(&guest, 1, 0)),
        None,
        Some(from(&guest, 1, 0)),
        Some(from(&host, 2, 0)),
        Some(from(&host, 3, 0)),
    ] {
        let changes = published.changes([(surface, sourced)]);
        let [TextInputRequest { session, .. }] = &changes[..] else {
            return Err(crate::test_error::TestError::Missing(
                "one published change",
            ));
        };
        numbers.push(session.as_ref().map(|session| session.id));
    }
    assert_eq!(
        numbers,
        [Some(1), Some(2), None, Some(3), Some(4), Some(5)].map(|id| id.map(SessionId))
    );
    Ok(())
}

#[test]
fn a_surface_that_is_gone_is_forgotten_without_a_request() -> TestResult {
    let surface = issued_surface_id(1)?;
    let view = ViewKey::default();
    let mut published = PublishedTextSessions::default();
    assert_eq!(
        published.changes([(surface, Some(from(&view, 1, 0)))]),
        [request(surface, Some(session(1, 0)))]
    );
    assert_eq!(published.changes([]), []);
    assert_eq!(
        published.changes([(surface, Some(from(&view, 1, 0)))]),
        [request(surface, Some(session(2, 0)))]
    );
    Ok(())
}
