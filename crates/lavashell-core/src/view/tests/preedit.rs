// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::input_method::{FieldText, Preedit, SurroundingText, TextCommand};
use crate::protected_text::ProtectedText;
use crate::scene::DrawCommand;
use std::ops::Range;

struct Composing {
    view: View,
    scene: Scene,
    value: State<String>,
    secret: ProtectedText,
}

impl Composing {
    fn typed(typed: &str) -> Result<Self, TestError> {
        let value = State::new(String::new());
        let secret = ProtectedText::new();
        let (field, protected) = (value.clone(), secret.clone());
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let field = field.clone();
            ui.layout(Axis::Vertical, Modifier::new(), |ui| {
                ui.text_input(
                    field.get(),
                    TextFieldOptions::default(),
                    Modifier::new().tag("field").then(sized()),
                    move |typed| field.set(typed),
                );
                ui.protected_input(
                    protected.clone(),
                    TextFieldOptions::default(),
                    Modifier::new().tag("secret").then(sized()),
                );
            });
        });
        let mut scene = Scene::default();
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        press_and_release(&mut view, &"field")?;
        view.input(InputEvent::Text(typed.to_owned()));
        let mut composing = Self {
            view,
            scene,
            value,
            secret,
        };
        composing.frame()?;
        Ok(composing)
    }

    fn frame(&mut self) -> TestResult {
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, 0)
    }

    fn preedit(&mut self, text: &str, cursor: Option<Range<usize>>) -> TestResult {
        let preedit = Preedit::new(text.to_owned(), cursor)?;
        self.view.apply_text(TextCommand::SetPreedit(Some(preedit)));
        self.frame()
    }

    fn painted_texts(&self) -> Vec<String> {
        (self.scene.commands().into_iter())
            .filter_map(|command| match command {
                DrawCommand::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    fn fills_as_wide_as(&self, text: &str) -> Vec<Rect> {
        let width = default_text_width(&self.view, text);
        (self.scene.commands().into_iter())
            .filter_map(|command| match command {
                DrawCommand::Fill { shape, .. } => Some(shape.bounds()),
                _ => None,
            })
            .filter(|bounds| bounds.width == width)
            .collect()
    }

    fn caret_rect(&self) -> Result<Rect, TestError> {
        (self.view.text_session())
            .and_then(|session| session.caret_rect)
            .required("the caret rectangle of a text session")
    }
}

fn left() -> InputEvent {
    InputEvent::Key {
        key: Key::Left,
        shift: false,
    }
}

#[test]
fn a_preedit_is_painted_underlined_at_the_cursor_and_leaves_the_value_unchanged() -> TestResult {
    let mut composing = Composing::typed("ad")?;
    composing.view.input(left());
    composing.frame()?;
    let start = composing.caret_rect()?;
    composing.preedit("bc", Some(1..1))?;
    assert_eq!(composing.value.get(), "ad");
    assert_eq!(composing.painted_texts(), ["abcd", ""]);
    let surrounding = SurroundingText::new("ad".into(), 1, 1)?;
    assert_eq!(
        composing.view.text_session().map(|session| session.text),
        Some(FieldText::Surrounding(surrounding))
    );
    let [underline] = composing
        .fills_as_wide_as("bc")
        .exactly("the underline of the preedit")?;
    assert_eq!(underline.x, start.x);
    assert!(underline.height < start.height);
    assert_eq!(underline.y + underline.height, start.y + start.height);
    let caret = composing.caret_rect()?;
    assert_eq!(
        (caret.x, caret.y),
        (start.x + default_text_width(&composing.view, "b"), start.y)
    );
    Ok(())
}

#[test]
fn a_preedit_removes_the_selected_text_and_takes_its_place() -> TestResult {
    let mut composing = Composing::typed("axyd")?;
    composing.view.input(left());
    composing.view.input(InputEvent::Key {
        key: Key::Left,
        shift: true,
    });
    composing.view.input(InputEvent::Key {
        key: Key::Left,
        shift: true,
    });
    composing.preedit("b", None)?;
    assert_eq!(composing.painted_texts(), ["abd", ""]);
    assert_eq!(composing.value.get(), "ad");
    composing
        .view
        .apply_text(TextCommand::Commit("BC".to_owned()));
    composing.frame()?;
    assert_eq!(composing.value.get(), "aBCd");
    assert_eq!(composing.painted_texts(), ["aBCd", ""]);
    assert_eq!(composing.fills_as_wide_as("b"), []);
    Ok(())
}

#[test]
fn the_selected_text_stays_removed_when_the_preedit_is_cleared() -> TestResult {
    let mut composing = Composing::typed("axyd")?;
    composing.view.input(left());
    composing.view.input(InputEvent::Key {
        key: Key::Left,
        shift: true,
    });
    composing.preedit("b", None)?;
    composing.view.apply_text(TextCommand::SetPreedit(None));
    composing.frame()?;
    assert_eq!(composing.value.get(), "axd");
    assert_eq!(composing.painted_texts(), ["axd", ""]);
    Ok(())
}

#[test]
fn a_cleared_preedit_is_no_longer_painted() -> TestResult {
    let mut composing = Composing::typed("ad")?;
    composing.preedit("bc", None)?;
    composing.view.apply_text(TextCommand::SetPreedit(None));
    composing.frame()?;
    assert_eq!(composing.painted_texts(), ["ad", ""]);
    assert_eq!(composing.value.get(), "ad");
    Ok(())
}

#[test]
fn typing_moving_the_cursor_or_moving_focus_ends_the_composition() -> TestResult {
    let mut composing = Composing::typed("ad")?;
    composing.preedit("bc", None)?;
    composing.view.input(InputEvent::Text("x".to_owned()));
    composing.frame()?;
    assert_eq!(composing.painted_texts(), ["adx", ""]);
    composing.preedit("bc", None)?;
    composing.view.input(left());
    composing.frame()?;
    assert_eq!(composing.painted_texts(), ["adx", ""]);
    composing.preedit("bc", None)?;
    composing.view.input(TAB);
    composing.frame()?;
    assert_eq!(composing.painted_texts(), ["adx", ""]);
    assert_eq!(composing.value.get(), "adx");
    Ok(())
}

#[test]
fn a_protected_field_shows_no_preedit() -> TestResult {
    let mut composing = Composing::typed("")?;
    composing.view.input(TAB);
    composing.view.input(InputEvent::Text("pw".to_owned()));
    composing.preedit("x", None)?;
    assert_eq!(composing.painted_texts(), ["", "••"]);
    assert_eq!(composing.secret.masked('•'), "••");
    Ok(())
}

#[test]
fn deleting_surrounding_text_removes_whole_characters_around_the_cursor() -> TestResult {
    let mut composing = Composing::typed("a雪bc🙂d")?;
    for _ in 0..4 {
        composing.view.input(left());
    }
    let delete = |before, after| TextCommand::DeleteSurrounding { before, after };
    composing.view.apply_text(delete(3, 4));
    assert_eq!(composing.value.get(), "a🙂d");
    composing.view.apply_text(delete(2, 0));
    assert_eq!(composing.value.get(), "🙂d");
    composing.view.apply_text(delete(0, 2));
    assert_eq!(composing.value.get(), "🙂d");
    Ok(())
}

#[test]
fn deleting_surrounding_text_ends_the_composition() -> TestResult {
    let mut composing = Composing::typed("abc")?;
    composing.preedit("x", None)?;
    composing.view.apply_text(TextCommand::DeleteSurrounding {
        before: 1,
        after: 0,
    });
    composing.frame()?;
    assert_eq!(composing.painted_texts(), ["ab", ""]);
    Ok(())
}

fn selection(composing: &Composing) -> Option<(usize, usize)> {
    match composing.view.text_session().map(|session| session.text) {
        Some(FieldText::Surrounding(surrounding)) => {
            Some((surrounding.cursor(), surrounding.anchor()))
        }
        _ => None,
    }
}

#[test]
fn setting_the_selection_moves_the_cursor_and_the_anchor_of_the_field() -> TestResult {
    let mut composing = Composing::typed("a雪bc🙂d")?;
    composing.view.apply_text(TextCommand::SetSelection {
        cursor: 4,
        anchor: 1,
    });
    assert_eq!(selection(&composing), Some((4, 1)));
    composing.view.input(InputEvent::Text("x".to_owned()));
    assert_eq!(composing.value.get(), "axbc🙂d");
    assert_eq!(selection(&composing), Some((2, 2)));
    composing.view.apply_text(TextCommand::SetSelection {
        cursor: 0,
        anchor: 0,
    });
    composing.view.input(InputEvent::Text("y".to_owned()));
    assert_eq!(composing.value.get(), "yaxbc🙂d");
    Ok(())
}

#[test]
fn a_selection_inside_a_character_or_past_the_text_moves_to_a_character_boundary() -> TestResult {
    let mut composing = Composing::typed("a雪b🙂")?;
    composing.view.apply_text(TextCommand::SetSelection {
        cursor: 2,
        anchor: 7,
    });
    assert_eq!(selection(&composing), Some((1, 5)));
    composing.view.apply_text(TextCommand::SetSelection {
        cursor: usize::MAX,
        anchor: 3,
    });
    assert_eq!(selection(&composing), Some((9, 1)));
    composing.view.input(InputEvent::Text("x".to_owned()));
    assert_eq!(composing.value.get(), "ax");
    Ok(())
}

#[test]
fn setting_the_selection_ends_the_composition_and_keeps_the_value() -> TestResult {
    let mut composing = Composing::typed("abc")?;
    composing.preedit("x", None)?;
    composing.view.apply_text(TextCommand::SetSelection {
        cursor: 1,
        anchor: 1,
    });
    composing.frame()?;
    assert_eq!(composing.painted_texts(), ["abc", ""]);
    assert_eq!(composing.value.get(), "abc");
    assert_eq!(selection(&composing), Some((1, 1)));
    Ok(())
}
