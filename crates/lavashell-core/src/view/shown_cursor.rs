// SPDX-License-Identifier: GPL-3.0-only
use super::component::index_of;
use super::paint::graft::grafted_namespace;
use super::{Cursor, Hit, View};
use crate::scene::tree::NamespaceId;
use crate::window::WindowGrab;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownCursor {
    Own(Cursor),
    Grafted(NamespaceId),
}

#[derive(Clone, Copy)]
pub(super) enum CursorHit<'a> {
    Passive(Cursor),
    Input(&'a Hit),
}

impl View {
    #[must_use]
    pub fn cursor(&self) -> ShownCursor {
        if let Some(captured) = self.routing.captured_cursor() {
            return self.shown_cursor(captured);
        }
        if let Some(grab) = self.hovered_window_grab().and_then(WindowGrab::cursor) {
            return ShownCursor::Own(grab);
        }
        (self.routing.hovered_cursor()).map_or(ShownCursor::Own(Cursor::default()), |hovered| {
            self.shown_cursor(hovered)
        })
    }

    fn shown_cursor(&self, hit: CursorHit<'_>) -> ShownCursor {
        match hit {
            CursorHit::Passive(cursor) => ShownCursor::Own(cursor),
            CursorHit::Input(hit) => match (hit.cursor, self.grafted_at(hit)) {
                (None, Some(namespace)) => ShownCursor::Grafted(namespace),
                (Some(_), _) | (None, None) => ShownCursor::Own(hit.cursor()),
            },
        }
    }

    fn grafted_at(&self, hit: &Hit) -> Option<NamespaceId> {
        grafted_namespace(&self.nodes[index_of(&self.nodes, hit.id)?])
    }
}
