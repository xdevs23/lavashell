// SPDX-License-Identifier: GPL-3.0-only
use super::component::index_of;
use super::composition::FieldPreedit;
use super::navigation::FocusDirection;
use super::{InputEvent, View};
use crate::geometry::Rect;
use crate::input_method::{
    FieldPresses, FieldText, Preedit, SessionId, SurroundingText, TextAction, TextCommand,
    TextHints, TextSession,
};
use crate::keyboard::Key;
use crate::scene::Transform;
use crate::ui::{FieldContent, Lines, NodeId, NodeKind};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Sessions {
    field: Option<NodeId>,
    last: SessionId,
    presses: FieldPresses,
}

impl Sessions {
    pub(super) fn press(&mut self, node: NodeId) {
        if self.field == Some(node) {
            self.presses.0 += 1;
        }
    }
}

impl View {
    pub fn apply_text(&mut self, command: TextCommand) {
        self.apply(command);
        self.finish_input();
    }

    pub(super) fn finish_input(&mut self) {
        self.apply_sent_text();
        self.apply_focus_request_to_current_tree();
        self.refresh_text_session();
    }

    fn apply_sent_text(&mut self) {
        while let Some(command) = self.editing.sender.receive() {
            self.apply(command);
        }
    }

    fn apply(&mut self, command: TextCommand) {
        let Some(field) = self.session_field() else {
            return;
        };
        let key = |key| InputEvent::Key { key, shift: false };
        match command {
            TextCommand::SetPreedit(preedit) => self.set_preedit(field, preedit),
            TextCommand::DeleteSurrounding { before, after } => {
                self.end_composition();
                self.edit(|edit, value| edit.delete_surrounding(value, before, after));
            }
            TextCommand::Commit(text) => self.handle(InputEvent::Text(text), None),
            TextCommand::DeleteBackward => self.handle(key(Key::Backspace), None),
            TextCommand::Key(code) => self.handle(key(code), None),
            TextCommand::Action(action) => self.handle(key(Key::Enter), Some(action)),
        }
    }

    fn set_preedit(&mut self, index: usize, preedit: Option<Preedit>) {
        let field = self.nodes[index].id;
        let composed = (preedit.filter(|_| !self.protected_index(index)))
            .map(|preedit| FieldPreedit { field, preedit });
        if composed.is_some() {
            self.edit(|edit, value| edit.replace(value, ""));
        }
        if self.editing.preedit != composed {
            self.editing.preedit = composed;
            self.redraw = true;
        }
    }

    pub(super) fn end_composition(&mut self) {
        if self.editing.preedit.take().is_some() {
            self.redraw = true;
        }
    }

    #[must_use]
    pub fn text_session(&self) -> Option<TextSession> {
        self.editing.sender.last_session()
    }

    pub(super) fn refresh_text_session(&mut self) {
        let field = self.session_field();
        let id = field.map(|index| self.nodes[index].id);
        if (self.editing.preedit.as_ref()).is_some_and(|preedit| Some(preedit.field) != id) {
            self.end_composition();
        }
        if id != self.editing.sessions.field {
            self.editing.sessions.field = id;
            if id.is_some() {
                self.editing.sessions.last = self.editing.sessions.last.next();
            }
            self.editing.sessions.presses = FieldPresses::default();
        }
        let session = field.and_then(|index| self.session_at(index));
        self.editing.sender.set_session(session);
    }

    fn session_at(&self, index: usize) -> Option<TextSession> {
        let node = &self.nodes[index];
        let NodeKind::TextInput { content, hints, .. } = &node.kind else {
            return None;
        };
        let text = match content {
            FieldContent::Protected(_) => FieldText::Protected,
            FieldContent::Plain { value, .. } => {
                FieldText::Surrounding(self.surrounding_text(node.id, value))
            }
        };
        Some(TextSession {
            id: self.editing.sessions.last,
            presses: self.editing.sessions.presses,
            hints: *hints,
            multiline: content.lines() == Lines::Several,
            text,
            caret_rect: self.field_caret_rect(index),
        })
    }

    fn surrounding_text(&self, id: NodeId, value: &str) -> SurroundingText {
        let shared = match self
            .editing
            .sender
            .last_session()
            .map(|session| session.text)
        {
            Some(FieldText::Surrounding(last)) if last.text() == value => {
                Arc::clone(last.shared_text())
            }
            _ => value.into(),
        };
        match self.editing.edits.get(&id) {
            Some(edit) => {
                SurroundingText::clamped(shared, edit.cursor, edit.anchor.unwrap_or(edit.cursor))
            }
            None => SurroundingText::clamped(shared, value.len(), value.len()),
        }
    }

    fn field_caret_rect(&self, index: usize) -> Option<Rect> {
        let id = self.nodes[index].id;
        let painted = (self.editing.positions.get(&id))
            .filter(|positions| self.text_value(index).as_deref() == Some(positions.value.as_str()))
            .and_then(|positions| {
                let hit = self.routing.hits.iter().find(|hit| hit.id == id)?;
                let origin = hit.input?.origin;
                let caret = positions.caret?;
                let laid_out =
                    Transform::moving(positions.scroll, origin, positions.scale).rect(caret);
                Some(self.routing.moving.shown(hit.area.group, laid_out))
            });
        painted.or_else(|| {
            (self.editing.sender.last_session())
                .filter(|last| last.id == self.editing.sessions.last)
                .and_then(|last| last.caret_rect)
        })
    }

    pub(super) fn session_field(&self) -> Option<usize> {
        let id = self.routing.selection_target()?;
        let index = index_of(&self.nodes, id)?;
        (matches!(self.nodes[index].kind, NodeKind::TextInput { .. })
            && !self.accessibility_semantics(index).state.form.read_only)
            .then_some(index)
    }

    pub(super) fn focused_hints(&self) -> Option<TextHints> {
        match &self.nodes[self.session_field()?].kind {
            NodeKind::TextInput { hints, .. } => Some(*hints),
            _ => None,
        }
    }

    pub(super) fn finish_text_action(&mut self, action: TextAction) {
        match action {
            TextAction::Next => self.cycle_focus(FocusDirection::Forward, |view, hit| {
                (hit.input).is_some_and(|target| {
                    matches!(view.nodes[target.index].kind, NodeKind::TextInput { .. })
                })
            }),
            TextAction::Done => {
                self.routing.focus.clear();
                self.redraw = true;
            }
            TextAction::Search | TextAction::Go | TextAction::Send => {}
        }
    }
}
