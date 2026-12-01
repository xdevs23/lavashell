// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::input_method::{FieldText, Preedit, TextCommand, TextHints};
use crate::keyboard::KeyStroke;

type TextPolicy = fn(&str) -> bool;
type KeyPolicy = fn(Shortcut) -> bool;

#[derive(Clone, Copy, Default)]
struct Handlers {
    text: Option<TextPolicy>,
    key: Option<KeyPolicy>,
}

#[derive(Clone, Copy, PartialEq)]
enum Barrier {
    Absent,
    Modal,
}

#[derive(Clone, Debug, PartialEq)]
enum Heard {
    Text {
        node: &'static str,
        text: String,
    },
    Key {
        node: &'static str,
        shortcut: Shortcut,
    },
    AppShortcut(Shortcut),
}

const SLASH: Shortcut = Shortcut::key(Key::Character('/'));

const TERMINAL: Handlers = Handlers {
    text: Some(|_| true),
    key: Some(|shortcut| {
        !matches!(shortcut.key, Key::Character(_)) || shortcut.control || shortcut.alt
    }),
};

const DECLINING: Handlers = Handlers {
    text: Some(|_| false),
    key: Some(|_| false),
};

const TAKING_TEXT: Handlers = Handlers {
    text: Some(|_| true),
    key: None,
};

const TAKING_KEYS: Handlers = Handlers {
    text: None,
    key: Some(|_| true),
};

fn text(node: &'static str, typed: &str) -> Heard {
    Heard::Text {
        node,
        text: typed.to_owned(),
    }
}

fn key(node: &'static str, shortcut: Shortcut) -> Heard {
    Heard::Key { node, shortcut }
}

fn typed(text: &str) -> InputEvent {
    InputEvent::Text(text.to_owned())
}

fn listening(node: &'static str, handlers: Handlers, heard: &State<Vec<Heard>>) -> Modifier {
    let mut modifier = Modifier::new().tag(node);
    if let Some(takes) = handlers.text {
        let heard = heard.clone();
        modifier = modifier.on_text(move |typed| {
            heard.update(|heard| heard.push(text(node, typed)));
            takes(typed)
        });
    }
    if let Some(takes) = handlers.key {
        let heard = heard.clone();
        modifier = modifier.on_key(move |shortcut| {
            heard.update(|heard| heard.push(key(node, shortcut)));
            takes(shortcut)
        });
    }
    modifier
}

struct Typing {
    view: View,
    scene: Scene,
    heard: State<Vec<Heard>>,
    outer_enabled: State<bool>,
}

impl Typing {
    fn composed(outer: Handlers, inner: Handlers, barrier: Barrier) -> Result<Self, TestError> {
        let heard = State::new(Vec::new());
        let outer_enabled = State::new(true);
        let (hearing, enabled) = (heard.clone(), outer_enabled.clone());
        let mut scene = Scene::default();
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let shortcuts = hearing.clone();
            ui.on_shortcut(SLASH, move || {
                shortcuts.update(|heard| heard.push(Heard::AppShortcut(SLASH)));
            });
            let outer = (listening("outer", outer, &hearing))
                .enabled(enabled.get())
                .size(300.dp(), 200.dp());
            let inner = listening("inner", inner, &hearing).size(100.dp(), 40.dp());
            ui.layout(Axis::Vertical, outer, |ui| match barrier {
                Barrier::Absent => ui.spacer(100.dp(), 40.dp(), inner),
                Barrier::Modal => {
                    ui.layout(Axis::Vertical, Modifier::new().modal(), |ui| {
                        ui.spacer(100.dp(), 40.dp(), inner);
                    });
                }
            });
        });
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        Ok(Self {
            view,
            scene,
            heard,
            outer_enabled,
        })
    }

    fn focus_inner(&mut self) -> TestResult {
        press_and_release(&mut self.view, &"inner")?;
        assert!(self.view.tagged_state(&"inner")?.focus.focused);
        self.heard.set(Vec::new());
        Ok(())
    }

    fn input(&mut self, inputs: impl IntoIterator<Item = InputEvent>) -> Vec<Heard> {
        for input in inputs {
            self.view.input(input);
        }
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        heard
    }
}

fn pressed(
    key: Option<Key>,
    text: Option<&str>,
    modifiers: InputModifiers,
) -> Result<InputEvent, TestError> {
    let stroke = KeyStroke {
        key,
        text: text.map(str::to_owned),
    };
    InputEvent::from_key_press(stroke, modifiers).required("an input event of the key press")
}

const MULTI_CHARACTER_TEXTS: [&str; 5] = ["fi", "e\u{301}", "👨‍👩‍👧‍👦", "hello", "ae"];

#[test]
fn multi_character_text_of_a_key_press_reaches_the_text_handler_of_the_focused_node() -> TestResult
{
    let mut typing = Typing::composed(Handlers::default(), TAKING_TEXT, Barrier::Absent)?;
    typing.focus_inner()?;
    for typed in MULTI_CHARACTER_TEXTS {
        let press = pressed(None, Some(typed), InputModifiers::default())?;
        assert_eq!(typing.input([press]), [text("inner", typed)], "{typed:?}");
    }
    Ok(())
}

#[test]
fn a_node_with_only_a_text_handler_takes_focus_from_the_keyboard() -> TestResult {
    let mut typing = Typing::composed(Handlers::default(), TAKING_TEXT, Barrier::Absent)?;
    assert_eq!(typing.input([TAB, typed("é")]), [text("inner", "é")]);
    assert!(typing.view.tagged_state(&"inner")?.focus.focused);
    Ok(())
}

#[test]
fn a_single_character_reaches_the_text_handler_and_skips_the_key_handler_it_satisfied() -> TestResult
{
    let both = Handlers {
        text: Some(|_| true),
        key: Some(|_| true),
    };
    let mut typing = Typing::composed(Handlers::default(), both, Barrier::Absent)?;
    typing.focus_inner()?;
    assert_eq!(typing.input([typed("a")]), [text("inner", "a")]);
    let shift_a = pressed(Some(Key::Character('A')), Some("A"), SHIFT_HELD)?;
    assert_eq!(typing.input([shift_a]), [text("inner", "A")]);
    Ok(())
}

#[test]
fn a_node_with_only_a_key_handler_receives_a_typed_character_as_its_key() -> TestResult {
    let mut typing = Typing::composed(Handlers::default(), TAKING_KEYS, Barrier::Absent)?;
    typing.focus_inner()?;
    let character = Shortcut::key(Key::Character('q'));
    assert_eq!(typing.input([typed("q")]), [key("inner", character)]);
    assert_eq!(typing.input([typed("fi")]), []);
    Ok(())
}

#[test]
fn a_terminal_takes_keys_and_shortcuts_in_its_key_handler_and_all_text_in_its_text_handler()
-> TestResult {
    let control = InputModifiers {
        control: true,
        ..InputModifiers::default()
    };
    let alt = InputModifiers {
        alt: true,
        ..InputModifiers::default()
    };
    let mut typing = Typing::composed(Handlers::default(), TERMINAL, Barrier::Absent)?;
    typing.focus_inner()?;
    let plain = InputModifiers::default();
    let inputs = [
        pressed(Some(Key::Character('a')), Some("a"), plain)?,
        pressed(Some(Key::Character('c')), Some("\u{3}"), control)?,
        pressed(Some(Key::Character('f')), Some("f"), alt)?,
        pressed(Some(Key::Enter), Some("\r"), plain)?,
        pressed(Some(Key::F1), None, plain)?,
        pressed(Some(Key::Up), None, plain)?,
        pressed(None, Some("👨‍👩‍👧‍👦"), plain)?,
        pressed(Some(Key::Space), Some(" "), plain)?,
        pressed(Some(Key::Space), Some(" "), control)?,
    ];
    let expected = [
        text("inner", "a"),
        key("inner", Shortcut::control(Key::Character('c'))),
        key(
            "inner",
            Shortcut {
                alt: true,
                ..Shortcut::key(Key::Character('f'))
            },
        ),
        key("inner", Shortcut::key(Key::Enter)),
        key("inner", Shortcut::key(Key::F1)),
        key("inner", Shortcut::key(Key::Up)),
        text("inner", "👨‍👩‍👧‍👦"),
        text("inner", " "),
        key("inner", Shortcut::control(Key::Space)),
    ];
    assert_eq!(typing.input(inputs), expected);
    Ok(())
}

#[test]
fn text_the_text_handler_declines_goes_to_the_key_handler_of_its_node_and_then_its_ancestor()
-> TestResult {
    let mut typing = Typing::composed(DECLINING, DECLINING, Barrier::Absent)?;
    typing.focus_inner()?;
    let character = Shortcut::key(Key::Character('q'));
    let expected = [
        text("inner", "q"),
        key("inner", character),
        text("outer", "q"),
        key("outer", character),
    ];
    assert_eq!(typing.input([typed("q")]), expected);
    let expected = [text("inner", "fi"), text("outer", "fi")];
    assert_eq!(typing.input([typed("fi")]), expected);
    Ok(())
}

#[test]
fn text_a_focused_node_takes_never_reaches_ancestor_keys_or_app_shortcuts() -> TestResult {
    let mut typing = Typing::composed(TAKING_KEYS, TAKING_TEXT, Barrier::Absent)?;
    typing.focus_inner()?;
    assert_eq!(typing.input([typed("/")]), [text("inner", "/")]);
    Ok(())
}

#[test]
fn text_a_focused_node_declines_reaches_the_ancestor_before_app_shortcuts() -> TestResult {
    let declining_text = Handlers {
        text: Some(|_| false),
        key: None,
    };
    let mut typing = Typing::composed(TAKING_TEXT, declining_text, Barrier::Absent)?;
    typing.focus_inner()?;
    let expected = [text("inner", "/"), text("outer", "/")];
    assert_eq!(typing.input([typed("/")]), expected);
    let mut typing = Typing::composed(Handlers::default(), declining_text, Barrier::Absent)?;
    typing.focus_inner()?;
    let expected = [text("inner", "/"), Heard::AppShortcut(SLASH)];
    assert_eq!(typing.input([typed("/")]), expected);
    Ok(())
}

#[test]
fn text_without_a_focused_node_reaches_no_text_handler() -> TestResult {
    let mut typing = Typing::composed(TAKING_TEXT, TAKING_TEXT, Barrier::Absent)?;
    assert_eq!(typing.input([typed("fi")]), []);
    assert_eq!(typing.input([typed("/")]), [Heard::AppShortcut(SLASH)]);
    Ok(())
}

#[test]
fn disabling_an_ancestor_takes_focus_and_text_from_its_descendant_and_from_itself() -> TestResult {
    let mut typing = Typing::composed(TAKING_TEXT, DECLINING, Barrier::Absent)?;
    typing.focus_inner()?;
    typing.outer_enabled.set(false);
    advance(&mut typing.scene, &mut typing.view, WINDOW_SIZE, 16)?;
    assert!(!typing.view.tagged_state(&"inner")?.focus.focused);
    assert_eq!(typing.input([typed("fi"), typed("q")]), []);
    Ok(())
}

#[test]
fn a_modal_barrier_stops_declined_text_from_reaching_ancestors_outside_it() -> TestResult {
    let mut typing = Typing::composed(TAKING_TEXT, DECLINING, Barrier::Modal)?;
    typing.focus_inner()?;
    let character = Shortcut::key(Key::Character('q'));
    let expected = [text("inner", "q"), key("inner", character)];
    assert_eq!(typing.input([typed("q")]), expected);
    assert_eq!(typing.input([typed("fi")]), [text("inner", "fi")]);
    Ok(())
}

#[test]
fn empty_text_reaches_no_handler() -> TestResult {
    let mut typing = Typing::composed(DECLINING, DECLINING, Barrier::Absent)?;
    typing.focus_inner()?;
    let empty_press = pressed(
        Some(Key::Character('a')),
        Some(""),
        InputModifiers::default(),
    )?;
    assert_eq!(typing.input([typed(""), empty_press]), []);
    Ok(())
}

#[test]
fn a_focused_node_with_a_text_handler_opens_a_text_session_over_its_bounds() -> TestResult {
    let mut typing = Typing::composed(Handlers::default(), TAKING_TEXT, Barrier::Absent)?;
    assert_eq!(typing.view.text_session(), None);
    typing.focus_inner()?;
    let session = typing.view.text_session().required("a text session")?;
    assert_eq!(session.text, FieldText::Unknown);
    assert_eq!(session.hints, TextHints::default());
    assert_eq!(
        session.caret_rect,
        Some(typing.view.tagged_bounds(&"inner")?)
    );
    Ok(())
}

#[test]
fn a_focused_node_with_only_a_key_handler_opens_no_text_session() -> TestResult {
    let mut typing = Typing::composed(Handlers::default(), TAKING_KEYS, Barrier::Absent)?;
    typing.focus_inner()?;
    assert_eq!(typing.view.text_session(), None);
    Ok(())
}

#[test]
fn text_deleted_around_the_cursor_by_an_input_method_leaves_a_text_handler_node_undrawn()
-> TestResult {
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let words = (Modifier::new().tag("words"))
            .user_select(true)
            .on_text(|_| true);
        ui.text("words", words);
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    press_and_release(&mut view, &"words")?;
    assert!(view.text_session().is_some());
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert!(!view.needs_visual_frame());
    view.apply_text(TextCommand::DeleteSurrounding {
        before: 1,
        after: 0,
    });
    assert!(!view.needs_visual_frame());
    Ok(())
}

#[test]
fn text_committed_by_an_input_method_reaches_the_text_handler_of_the_focused_node() -> TestResult {
    let mut typing = Typing::composed(Handlers::default(), TERMINAL, Barrier::Absent)?;
    typing.focus_inner()?;
    let preedit = Preedit::new("f".to_owned(), None)?;
    let commands = [
        TextCommand::SetPreedit(Some(preedit)),
        TextCommand::Commit("fi".to_owned()),
        TextCommand::DeleteSurrounding {
            before: 1,
            after: 0,
        },
        TextCommand::DeleteBackward,
    ];
    for command in commands {
        typing.view.apply_text(command);
    }
    let expected = [
        text("inner", "fi"),
        key("inner", Shortcut::key(Key::Backspace)),
    ];
    assert_eq!(typing.heard.get(), expected);
    Ok(())
}

#[test]
fn a_disabled_node_with_a_text_handler_closes_its_text_session() -> TestResult {
    let mut typing = Typing::composed(TAKING_TEXT, TAKING_TEXT, Barrier::Absent)?;
    typing.focus_inner()?;
    assert!(typing.view.text_session().is_some());
    typing.outer_enabled.set(false);
    advance(&mut typing.scene, &mut typing.view, WINDOW_SIZE, 16)?;
    assert_eq!(typing.view.text_session(), None);
    typing.view.apply_text(TextCommand::Commit("fi".to_owned()));
    assert_eq!(typing.heard.get(), []);
    Ok(())
}

#[test]
fn between_frames_the_text_session_of_a_text_handler_lies_where_an_animated_offset_shows_its_node()
-> TestResult {
    use crate::animation::Animation;
    use std::time::Duration;
    let offset = Animation::new(Point::new(0.dp(), 0.dp()))?;
    let animation = offset.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let terminal = (Modifier::new().tag("terminal"))
            .animated_offset(animation.clone())
            .on_text(|_| true);
        ui.spacer(100.dp(), 40.dp(), terminal);
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    press_and_release(&mut view, &"terminal")?;
    offset.animate_to(
        Point::new(100.dp(), 0.dp()),
        crate::spring!(Duration::from_millis(450), 0.85),
    )?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 100)?;
    let caret_rect = |view: &View| view.text_session().and_then(|session| session.caret_rect);
    let painted = caret_rect(&view).required("the caret rectangle of a painted frame")?;
    view.record_presentation(Duration::from_millis(300));
    view.apply_text(TextCommand::SetPreedit(None));
    let presented = caret_rect(&view);
    advance(&mut scene, &mut view, WINDOW_SIZE, 300)?;
    let repainted = caret_rect(&view).required("the caret rectangle of a repainted frame")?;
    assert!(repainted.x > painted.x);
    assert_eq!(presented, Some(repainted));
    Ok(())
}
