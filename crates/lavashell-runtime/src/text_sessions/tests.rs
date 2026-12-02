// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::input_method::{FieldPresses, FieldText, SessionId, TextHints};

const FIRST: SurfaceId = SurfaceId::numbered(1);
const SECOND: SurfaceId = SurfaceId::numbered(2);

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
fn a_session_is_published_once_and_again_only_when_it_changes() {
    let mut published = PublishedTextSessions::default();
    assert_eq!(published.changes([(FIRST, None), (SECOND, None)]), []);
    let opened = [(FIRST, Some(session(1))), (SECOND, None)];
    assert_eq!(
        published.changes(opened.clone()),
        [request(FIRST, Some(session(1)))]
    );
    assert_eq!(published.changes(opened), []);
    let changed = [(FIRST, Some(session(2))), (SECOND, Some(session(1)))];
    assert_eq!(
        published.changes(changed),
        [
            request(FIRST, Some(session(2))),
            request(SECOND, Some(session(1)))
        ]
    );
    assert_eq!(
        published.changes([(FIRST, None), (SECOND, Some(session(1)))]),
        [request(FIRST, None)]
    );
}

#[test]
fn a_surface_that_is_gone_is_forgotten_without_a_request() {
    let mut published = PublishedTextSessions::default();
    let _opened = published.changes([(FIRST, Some(session(1)))]);
    assert_eq!(published.changes([]), []);
    assert_eq!(
        published.changes([(FIRST, Some(session(1)))]),
        [request(FIRST, Some(session(1)))]
    );
}
