// SPDX-License-Identifier: GPL-3.0-only
use crate::default_action::DefaultAction;
use lavashell_core::geometry::Rect;
use lavashell_core::input_method::{
    EchoRecognition, Echoes, FieldPresses, FieldText, SessionId, TextAction, TextCommand,
    TextSession,
};
use lavashell_core::keyboard::Key;
use lavashell_core::surface::SurfaceId;
use std::iter;
use std::str::FromStr;
use textarea_text::ShownText;

mod anchor;
mod attributes;
mod textarea_text;

pub use anchor::{
    AnchorCanvas, CssEdges, CssPoint, CssRect, CssSize, FixedContainingBlock, LinearTransform2d,
    place_input_anchor,
};
pub use attributes::TextareaAttributes;
pub use textarea_text::{SelectionDirection, TextareaState, UnknownSelectionDirection};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextareaEvent {
    BeforeInput(InputType),
    Input(TextareaState),
    SelectionChange(TextareaState),
    CompositionStart(TextareaState),
    CompositionUpdate {
        data: Option<String>,
        textarea: TextareaState,
    },
    CompositionEnd {
        data: Option<String>,
        textarea: TextareaState,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputType {
    InsertLineBreak,
    InsertParagraph,
    DeleteContentBackward,
    DeleteContentForward,
    HistoryUndo,
    HistoryRedo,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the input type {0:?} needs nothing beyond the edit of the textarea")]
pub struct UnhandledInputType(pub String);

// https://www.w3.org/TR/2026/WD-input-events-2-20261120/#interface-InputEvent-Attributes
impl FromStr for InputType {
    type Err = UnhandledInputType;

    fn from_str(name: &str) -> Result<Self, UnhandledInputType> {
        match name {
            "insertLineBreak" => Ok(Self::InsertLineBreak),
            "insertParagraph" => Ok(Self::InsertParagraph),
            "deleteContentBackward" => Ok(Self::DeleteContentBackward),
            "deleteContentForward" => Ok(Self::DeleteContentForward),
            "historyUndo" => Ok(Self::HistoryUndo),
            "historyRedo" => Ok(Self::HistoryRedo),
            unhandled => Err(UnhandledInputType(unhandled.to_owned())),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextareaCommand {
    Focus,
    Blur,
    SetValueAndSelection(TextareaState),
    MoveAnchorRect(Rect),
    SetInputAttributes(TextareaAttributes),
}

#[derive(Debug, PartialEq)]
pub(crate) struct TextareaOutcome {
    pub(crate) edits: Option<(SurfaceId, Vec<TextCommand>)>,
    pub(crate) textarea: Vec<TextareaCommand>,
    pub(crate) default_action: DefaultAction,
}

impl TextareaOutcome {
    fn unhandled() -> Self {
        Self {
            edits: None,
            textarea: Vec::new(),
            default_action: DefaultAction::Run,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct TextareaMirror {
    session: Option<MirroredSession>,
}

#[derive(Debug)]
struct MirroredSession {
    surface: SurfaceId,
    id: SessionId,
    presses: FieldPresses,
    action: Option<TextAction>,
    attributes: TextareaAttributes,
    caret_rect: Option<Rect>,
    field: Option<ShownText>,
    composition: Option<ShownText>,
    echoes: Echoes,
}

impl TextareaMirror {
    pub(crate) fn surface(&self) -> Option<SurfaceId> {
        self.session.as_ref().map(|session| session.surface)
    }

    pub(crate) fn change_session(
        &mut self,
        surface: SurfaceId,
        session: Option<TextSession>,
    ) -> Vec<TextareaCommand> {
        let current = self
            .session
            .as_mut()
            .filter(|current| current.surface == surface);
        match (session, current) {
            (None, Some(_)) => {
                self.session = None;
                vec![TextareaCommand::Blur]
            }
            (None, None) => Vec::new(),
            (Some(session), Some(current)) if current.id == session.id => current.update(&session),
            (Some(session), Some(_) | None) => {
                let (opened, commands) = MirroredSession::open(surface, &session);
                self.session = Some(opened);
                commands
            }
        }
    }

    pub(crate) fn end_session_on(&mut self, surface: SurfaceId) -> Vec<TextareaCommand> {
        self.change_session(surface, None)
    }

    pub(crate) fn handle(&mut self, event: TextareaEvent) -> TextareaOutcome {
        let Some(session) = &mut self.session else {
            return TextareaOutcome::unhandled();
        };
        let surface = session.surface;
        let (commands, textarea, default_action) = match event {
            TextareaEvent::BeforeInput(input_type) => session.before_input(input_type),
            TextareaEvent::Input(textarea) | TextareaEvent::SelectionChange(textarea) => {
                session.follow(textarea)
            }
            TextareaEvent::CompositionStart(textarea) => session.start_composition(textarea),
            TextareaEvent::CompositionUpdate { data, textarea } => {
                session.update_composition(data.as_deref(), textarea)
            }
            TextareaEvent::CompositionEnd { data, textarea } => {
                session.end_composition(data, textarea)
            }
        };
        TextareaOutcome {
            edits: (!commands.is_empty()).then_some((surface, commands)),
            textarea,
            default_action,
        }
    }
}

type Handled = (Vec<TextCommand>, Vec<TextareaCommand>, DefaultAction);

impl MirroredSession {
    fn open(surface: SurfaceId, session: &TextSession) -> (Self, Vec<TextareaCommand>) {
        let field = ShownText::of_field(&session.text);
        let attributes = attributes_of(session);
        let shown = field.clone().unwrap_or_default();
        let commands = [TextareaCommand::SetInputAttributes(attributes)]
            .into_iter()
            .chain(shown.show())
            .chain(session.caret_rect.map(TextareaCommand::MoveAnchorRect))
            .chain([TextareaCommand::Focus])
            .collect();
        let opened = Self {
            surface,
            id: session.id,
            presses: session.presses,
            action: session.hints.action,
            attributes,
            caret_rect: session.caret_rect,
            field,
            composition: None,
            echoes: Echoes::default(),
        };
        (opened, commands)
    }

    fn update(&mut self, session: &TextSession) -> Vec<TextareaCommand> {
        let mut commands = Vec::new();
        let pressed_again = session.presses != self.presses;
        self.presses = session.presses;
        let attributes = attributes_of(session);
        if attributes != self.attributes {
            self.attributes = attributes;
            commands.push(TextareaCommand::SetInputAttributes(attributes));
        }
        self.action = session.hints.action;
        if session.caret_rect != self.caret_rect {
            self.caret_rect = session.caret_rect;
            commands.extend(session.caret_rect.map(TextareaCommand::MoveAnchorRect));
        }
        if self.composition.is_none() {
            commands.extend(self.follow_field(&session.text));
        }
        if pressed_again {
            commands.push(TextareaCommand::Focus);
        }
        commands
    }

    fn follow_field(&mut self, text: &FieldText) -> Option<TextareaCommand> {
        if let FieldText::Surrounding(surrounding) = text
            && self.echoes.recognize(surrounding) == EchoRecognition::Echo
        {
            return None;
        }
        self.echoes.forget();
        let field = ShownText::of_field(text);
        if field == self.field {
            return None;
        }
        let shown = field.clone().unwrap_or_default().show();
        self.field = field;
        shown
    }

    fn before_input(&self, input_type: InputType) -> Handled {
        let prevented = |commands: Vec<TextCommand>| (commands, Vec::new(), DefaultAction::Prevent);
        match (input_type, &self.field) {
            (InputType::InsertLineBreak | InputType::InsertParagraph, _) => {
                prevented(vec![self.enter_command()])
            }
            (InputType::HistoryUndo | InputType::HistoryRedo, _) => prevented(Vec::new()),
            (InputType::DeleteContentBackward, None) => {
                prevented(vec![TextCommand::DeleteBackward])
            }
            (InputType::DeleteContentForward, None) => {
                prevented(vec![TextCommand::Key(Key::Delete)])
            }
            (InputType::DeleteContentBackward | InputType::DeleteContentForward, Some(_)) => {
                (Vec::new(), Vec::new(), DefaultAction::Run)
            }
        }
    }

    fn enter_command(&self) -> TextCommand {
        match self.action {
            Some(action) if !self.attributes.multiline => TextCommand::Action(action),
            Some(_) | None => TextCommand::Key(Key::Enter),
        }
    }

    fn follow(&mut self, textarea: TextareaState) -> Handled {
        if self.composition.is_some() {
            return (Vec::new(), Vec::new(), DefaultAction::Run);
        }
        let typed = ShownText::of_textarea(textarea);
        let (commands, emptied) = self.take_typed(None, typed);
        (commands, emptied, DefaultAction::Run)
    }

    fn start_composition(&mut self, textarea: TextareaState) -> Handled {
        let typed = ShownText::of_textarea(textarea);
        let (commands, emptied) = self.take_typed(None, typed.clone());
        self.composition = Some(typed);
        (commands, emptied, DefaultAction::Run)
    }

    fn update_composition(&self, data: Option<&str>, textarea: TextareaState) -> Handled {
        let (Some(base), Some(data)) = (&self.composition, data) else {
            return (Vec::new(), Vec::new(), DefaultAction::Run);
        };
        let preedit = base.preedit(data, &ShownText::of_textarea(textarea));
        (
            vec![TextCommand::SetPreedit(preedit)],
            Vec::new(),
            DefaultAction::Run,
        )
    }

    fn end_composition(&mut self, data: Option<String>, textarea: TextareaState) -> Handled {
        let typed = ShownText::of_textarea(textarea);
        let Some(base) = self.composition.take() else {
            let (commands, emptied) = self.take_typed(None, typed);
            return (commands, emptied, DefaultAction::Run);
        };
        let (finished, committed) = match data {
            Some(data) => {
                let committed = base.committing(&data);
                let finished = if data.is_empty() {
                    vec![TextCommand::SetPreedit(None)]
                } else {
                    vec![TextCommand::Commit(data), TextCommand::SetPreedit(None)]
                };
                (finished, Some(committed))
            }
            None => (vec![TextCommand::SetPreedit(None)], None),
        };
        let (corrections, emptied) = self.take_typed(committed.as_ref(), typed);
        let commands = finished.into_iter().chain(corrections).collect();
        (commands, emptied, DefaultAction::Run)
    }

    fn take_typed(
        &mut self,
        committed: Option<&ShownText>,
        typed: ShownText,
    ) -> (Vec<TextCommand>, Vec<TextareaCommand>) {
        match &self.field {
            Some(field) => {
                let known = committed.unwrap_or(field);
                let edits = known.edits_into(&typed);
                if committed.is_some() || !edits.is_empty() {
                    let shown = iter::once(field)
                        .chain(committed)
                        .chain(edits.iter().map(|(_, shown)| shown));
                    self.echoes.expect(shown.map(ShownText::expected));
                }
                let commands = edits.into_iter().map(|(command, _)| command).collect();
                self.field = Some(typed);
                (commands, Vec::new())
            }
            None if typed.is_empty() => (Vec::new(), Vec::new()),
            None => {
                let commands = (committed.is_none())
                    .then(|| TextCommand::Commit(typed.into_value()))
                    .into_iter()
                    .collect();
                (commands, ShownText::default().show().into_iter().collect())
            }
        }
    }
}

fn attributes_of(session: &TextSession) -> TextareaAttributes {
    let concealed = matches!(session.text, FieldText::Protected);
    TextareaAttributes::of(session.hints, session.multiline, concealed)
}

#[cfg(test)]
mod tests;
