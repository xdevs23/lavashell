// SPDX-License-Identifier: GPL-3.0-only
use super::input::{pointer_enters, primary_button};
use super::*;
use crate::test_host::{FIELD_VIEWPORT, FieldView, field_view};
use lavashell_core::geometry::Point;
use lavashell_core::input_method::{FieldText, Preedit, SurroundingText, TextCommand, TextSession};
use lavashell_core::keyboard::{Key, KeyStroke};
use lavashell_core::prelude::Modifier;
use lavashell_core::reactive::State;
use lavashell_platform::{
    DeviceEvent, InputSerial, KeyAction, KeyboardDevice, PressState, SurfaceEvent, TextInputRequest,
};

const KEYBOARD: KeyboardDevice = KeyboardDevice(1);

struct Editor {
    views: Views,
    value: State<String>,
}

impl Editor {
    fn offering(offered: impl IntoIterator<Item = Capability>) -> Result<Self, TestError> {
        let FieldView { view, value, .. } = field_view(Modifier::new())?;
        let size = FIELD_VIEWPORT.size;
        let window = Window::new("editor", "test.app").size(size.width, size.height);
        let views = views_of(vec![SurfaceSetup::Window(window, Box::new(view))], offered)?;
        Ok(Self { views, value })
    }

    fn sessions(
        &mut self,
        events: impl IntoIterator<Item = PlatformEvent>,
    ) -> Result<Vec<TextInputRequest>, TestError> {
        Ok((self.views.step(events)?.into_iter())
            .filter_map(|request| match request {
                PlatformRequest::TextInput(request) => Some(request),
                _ => None,
            })
            .collect())
    }

    fn only_session(
        &mut self,
        events: impl IntoIterator<Item = PlatformEvent>,
        what: &'static str,
    ) -> Result<TextInputRequest, TestError> {
        let [published] = <[_; 1]>::try_from(self.sessions(events)?)
            .map_err(|_other_count_of_sessions| TestError::Missing(what))?;
        assert_eq!(published.surface, window_surface()?);
        Ok(published)
    }

    fn opened_session(&mut self) -> Result<TextSession, TestError> {
        let press = press_at(Point::new(11.dp(), 5.dp()))?;
        let opened = self.only_session(press, "the session opened by a press")?;
        opened
            .session
            .ok_or(TestError::Missing("the opened text session"))
    }
}

fn press_at(at: Point) -> Result<[PlatformEvent; 3], IdsExhausted> {
    Ok([
        pointer_enters(window_surface()?),
        primary_button(PressState::Pressed, at),
        primary_button(PressState::Released, at),
    ])
}

fn key_press(key: Option<Key>, text: Option<&str>) -> Result<[PlatformEvent; 2], IdsExhausted> {
    let focus = DeviceEvent::KeyboardFocus {
        keyboard: KEYBOARD,
        surface: Some(window_surface()?),
    };
    let press = DeviceEvent::Key {
        keyboard: KEYBOARD,
        code: 30,
        stroke: KeyStroke {
            key,
            text: text.map(str::to_owned),
        },
        action: KeyAction::Pressed(InputSerial(1)),
    };
    Ok([PlatformEvent::Device(focus), PlatformEvent::Device(press)])
}

fn surrounding(session: Option<&TextSession>) -> Option<&SurroundingText> {
    match &session?.text {
        FieldText::Surrounding(surrounding) => Some(surrounding),
        FieldText::Protected | FieldText::Unknown => None,
    }
}

fn text_command(surface: SurfaceId, command: TextCommand) -> PlatformEvent {
    PlatformEvent::Surface(surface, SurfaceEvent::Text(command))
}

#[test]
fn a_focused_field_publishes_its_session_once_and_again_on_each_change() -> TestResult {
    let mut editor = Editor::offering(Capability::ALL)?;
    assert_eq!(editor.sessions([])?, []);
    let opened = editor.opened_session()?;
    let cursor = surrounding(Some(&opened)).map(SurroundingText::cursor);
    assert_eq!(editor.sessions([])?, []);
    let typed = editor.only_session(key_press(None, Some("x"))?, "the session after typing")?;
    let after_typing = surrounding(typed.session.as_ref()).map(SurroundingText::cursor);
    assert_eq!(after_typing, cursor.map(|cursor| cursor + 1));
    let left = key_press(Some(Key::Left), None)?;
    let moved = editor.only_session(left, "the session after moving the caret")?;
    assert_eq!(
        surrounding(moved.session.as_ref()).map(SurroundingText::cursor),
        cursor
    );
    let blurred = editor.sessions(press_at(Point::new(200.dp(), 90.dp()))?)?;
    let closed = TextInputRequest {
        surface: window_surface()?,
        session: None,
    };
    assert_eq!(blurred, [closed]);
    Ok(())
}

#[test]
fn a_platform_without_input_methods_gets_no_session() -> TestResult {
    let mut editor = Editor::offering([Capability::Accessibility])?;
    assert_eq!(editor.sessions(press_at(Point::new(11.dp(), 5.dp()))?)?, []);
    assert!(
        editor
            .views
            .actor
            .surfaces
            .records()
            .open_view(window_surface()?)
            .is_some_and(|view| view.text_session().is_some())
    );
    Ok(())
}

#[test]
fn text_commands_of_the_platform_edit_the_focused_field_and_ask_for_a_frame() -> TestResult {
    let mut editor = Editor::offering(Capability::ALL)?;
    let opened = editor.opened_session()?;
    let cursor = surrounding(Some(&opened))
        .map(SurroundingText::cursor)
        .ok_or(TestError::Missing("the cursor of the field"))?;
    let after_cursor = editor.value.get()[cursor..].to_owned();
    let commands = [
        TextCommand::SetPreedit(Some(Preedit::new("q".to_owned(), None)?)),
        TextCommand::DeleteSurrounding {
            before: cursor,
            after: 0,
        },
        TextCommand::Commit("Z".to_owned()),
        TextCommand::SetPreedit(Some(Preedit::new("w".to_owned(), None)?)),
    ];
    let surface = window_surface()?;
    let events = commands.map(|command| ViewInput::Platform(text_command(surface, command)));
    editor.views.actor.handle_batch(events.into())?;
    assert_eq!(editor.value.get(), format!("Z{after_cursor}"));
    let view = (editor
        .views
        .actor
        .surfaces
        .records()
        .open_view(window_surface()?))
    .ok_or(TestError::Missing("the open window"))?;
    assert!(view.needs_visual_frame());
    let published = editor.sessions([])?;
    let republished = published
        .first()
        .and_then(|request| surrounding(request.session.as_ref()));
    assert_eq!(
        republished.map(SurroundingText::text),
        Some(editor.value.get().as_str())
    );
    Ok(())
}
