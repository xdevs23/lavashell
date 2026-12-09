// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestResult;
use lavashell_core::input_method::{
    Capitalization, FieldPresses, OffBoundary, Preedit, SurroundingText, TextHints, TextPurpose,
};
use lavashell_core::units::Dp;
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::issued_surface_id;

fn surrounding(text: &str, cursor: usize, anchor: usize) -> Result<FieldText, OffBoundary> {
    SurroundingText::new(text.into(), cursor, anchor).map(FieldText::Surrounding)
}

fn session(id: u64, text: FieldText) -> TextSession {
    TextSession {
        id: SessionId(id),
        presses: FieldPresses(0),
        hints: TextHints::default(),
        multiline: false,
        text,
        caret_rect: None,
    }
}

fn textarea(value: &str, selection_start: u32, selection_end: u32) -> TextareaState {
    TextareaState {
        value: value.to_owned(),
        selection_start,
        selection_end,
        direction: SelectionDirection::Forward,
    }
}

fn shown(value: &str, selection_start: u32, selection_end: u32) -> TextareaCommand {
    TextareaCommand::SetValueAndSelection(textarea(value, selection_start, selection_end))
}

fn caret_rect(x: f64) -> Rect {
    Rect {
        x: Dp::new(x),
        y: Dp::new(4.0),
        width: Dp::new(1.0),
        height: Dp::new(16.0),
    }
}

struct Editing {
    mirror: TextareaMirror,
    surface: SurfaceId,
}

impl Editing {
    fn open(session: TextSession) -> Result<Self, IdsExhausted> {
        let mut mirror = TextareaMirror::default();
        let surface = issued_surface_id(0)?;
        let opened = mirror.change_session(surface, Some(session));
        assert_eq!(opened.last(), Some(&TextareaCommand::Focus));
        Ok(Self { mirror, surface })
    }

    fn edits(&mut self, event: TextareaEvent) -> Vec<TextCommand> {
        let outcome = self.mirror.handle(event);
        assert_eq!(outcome.textarea, []);
        assert_eq!(outcome.default_action, DefaultAction::Run);
        outcome.edits_on(self.surface)
    }
}

fn opening_commands(session: TextSession) -> Result<Vec<TextareaCommand>, IdsExhausted> {
    let mut mirror = TextareaMirror::default();
    Ok(mirror.change_session(issued_surface_id(0)?, Some(session)))
}

impl TextareaOutcome {
    fn edits_on(self, surface: SurfaceId) -> Vec<TextCommand> {
        self.edits
            .map(|(edited, commands)| {
                assert_eq!(edited, surface);
                commands
            })
            .unwrap_or_default()
    }
}

fn plain_attributes(concealed: bool) -> TextareaAttributes {
    TextareaAttributes {
        input_mode: "text",
        enter_key_hint: None,
        autocapitalize: "none",
        spellcheck: !concealed,
        multiline: false,
        concealed,
    }
}

mod anchor;
mod composing;
mod hidden_text;
mod line_breaks_and_history;
mod reading_names;
mod sessions;
mod typing_into_known_text;
