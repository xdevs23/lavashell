// SPDX-License-Identifier: GPL-3.0-only
use super::component::index_of;
use super::composition::FieldPreedit;
use super::graft::FromWindow;
use super::navigation::FocusDirection;
use super::{InputEvent, View};
use crate::geometry::Rect;
use crate::input_method::{
    FieldPresses, FieldText, Preedit, SessionId, SurroundingText, TextAction, TextCommand,
    TextHints, TextSession,
};
use crate::keyboard::Key;
use crate::scene::Transform;
use crate::ui::{FieldContent, InputKind, Lines, NodeId, NodeKind};
use std::sync::Arc;

#[derive(Clone, Copy)]
enum SessionTarget {
    Field(usize),
    TextHandler(usize),
}

impl SessionTarget {
    fn index(self) -> usize {
        match self {
            Self::Field(index) | Self::TextHandler(index) => index,
        }
    }
}

#[derive(Default)]
pub(super) struct Sessions {
    target: Option<NodeId>,
    last: SessionId,
    presses: FieldPresses,
}

impl Sessions {
    pub(super) fn press(&mut self, node: NodeId) {
        if self.target == Some(node) {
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
        let Some(target) = self.session_target() else {
            return;
        };
        let key = |key| InputEvent::Key { key, shift: false };
        match command {
            TextCommand::SetPreedit(preedit) => self.set_preedit(target, preedit),
            TextCommand::DeleteSurrounding { before, after } => {
                if let SessionTarget::Field(_) = target {
                    self.end_composition();
                    self.edit(|edit, value| edit.delete_surrounding(value, before, after));
                }
            }
            TextCommand::SetSelection { cursor, anchor } => {
                if let SessionTarget::Field(_) = target {
                    self.end_composition();
                    self.edit(|edit, value| edit.select(value, cursor, anchor));
                }
            }
            TextCommand::Commit(text) => self.handle(InputEvent::Text(text), None, &mut FromWindow),
            TextCommand::DeleteBackward => self.handle(key(Key::Backspace), None, &mut FromWindow),
            TextCommand::Key(code) => self.handle(key(code), None, &mut FromWindow),
            TextCommand::Action(action) => {
                self.handle(key(Key::Enter), Some(action), &mut FromWindow);
            }
        }
    }

    fn set_preedit(&mut self, target: SessionTarget, preedit: Option<Preedit>) {
        let composed = match target {
            SessionTarget::Field(index) if !self.protected_index(index) => {
                let field = self.nodes[index].id;
                preedit.map(|preedit| FieldPreedit { field, preedit })
            }
            SessionTarget::Field(_) | SessionTarget::TextHandler(_) => None,
        };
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
        let target = self.session_target();
        let id = target.map(|target| self.nodes[target.index()].id);
        if (self.editing.preedit.as_ref()).is_some_and(|preedit| Some(preedit.field) != id) {
            self.end_composition();
        }
        if id != self.editing.sessions.target {
            self.editing.sessions.target = id;
            if id.is_some() {
                self.editing.sessions.last = self.editing.sessions.last.next();
            }
            self.editing.sessions.presses = FieldPresses::default();
        }
        let session = target.and_then(|target| match target {
            SessionTarget::Field(index) => self.field_session(index),
            SessionTarget::TextHandler(index) => Some(self.text_handler_session(index)),
        });
        self.editing.sender.set_session(session);
    }

    fn text_handler_session(&self, index: usize) -> TextSession {
        let id = self.nodes[index].id;
        let hit = self.routing.hits.iter().find(|hit| hit.id == id);
        TextSession {
            id: self.editing.sessions.last,
            presses: self.editing.sessions.presses,
            hints: TextHints::default(),
            multiline: false,
            text: FieldText::Unknown,
            caret_rect: hit.map(|hit| self.routing.moving.shown(hit.area.group, hit.area.rect)),
        }
    }

    fn field_session(&self, index: usize) -> Option<TextSession> {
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

    fn session_target(&self) -> Option<SessionTarget> {
        (self.session_field().map(SessionTarget::Field))
            .or_else(|| self.session_text_handler().map(SessionTarget::TextHandler))
    }

    fn session_text_handler(&self) -> Option<usize> {
        let id = self.routing.focus.node()?;
        let index = index_of(&self.nodes, id)?;
        let node = &self.nodes[index];
        (node.typed_text_action.is_some()
            && !matches!(node.kind, NodeKind::TextInput { .. })
            && self.reaches(index, InputKind::Text)
            && self.routing.hits.iter().any(|hit| hit.id == id))
        .then_some(index)
    }

    pub(super) fn session_field(&self) -> Option<usize> {
        let id = self.routing.selection_target()?;
        let index = index_of(&self.nodes, id)?;
        (matches!(self.nodes[index].kind, NodeKind::TextInput { .. })
            && !self.accessibility_semantics(index).state.form.read_only
            && self.reaches(index, InputKind::Text))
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
