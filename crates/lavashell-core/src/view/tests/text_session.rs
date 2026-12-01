// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::input_method::{
    Capitalization, FieldPresses, FieldText, SessionId, SurroundingText, TextAction, TextHints,
    TextPurpose, TextSession,
};
use crate::protected_text::ProtectedText;
use crate::scroll::ScrollState;

fn key(key: Key, shift: bool) -> InputEvent {
    InputEvent::Key { key, shift }
}

struct FieldsFixture {
    view: View,
    session: State<Option<TextSession>>,
}

fn fields(scene: &mut Scene) -> Result<FieldsFixture, TestError> {
    let query = State::new(String::new());
    let read = State::new(None);
    let seen = read.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (query, seen) = (query.clone(), seen.clone());
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            let search = TextHints {
                action: Some(TextAction::Search),
                purpose: TextPurpose::Url,
                capitalization: Capitalization::Sentences,
            };
            ui.text_input(
                query.get(),
                TextFieldOptions {
                    hints: search,
                    ..TextFieldOptions::default()
                },
                Modifier::new().tag("search").then(sized()),
                move |value| query.set(value),
            );
            ui.text_input(
                "",
                TextFieldOptions::default(),
                Modifier::new().tag("plain").then(sized()),
                |_| {},
            );
            ui.protected_input(
                ProtectedText::new(),
                TextFieldOptions::default(),
                Modifier::new().tag("secret").then(sized()),
            );
            ui.scoped("observer", Modifier::new(), move |ui| {
                seen.set(ui.text_sender().session());
            });
        });
    });
    advance(scene, &mut view, WINDOW_SIZE, 0)?;
    Ok(FieldsFixture {
        view,
        session: read,
    })
}

#[test]
fn a_field_starts_a_session_when_it_gains_focus_and_counts_the_presses_on_it() -> TestResult {
    let mut scene = Scene::default();
    let FieldsFixture {
        mut view,
        session: seen,
    } = fields(&mut scene)?;
    let search = view.tagged_center(&"search")?;
    let plain = view.tagged_center(&"plain")?;
    assert_eq!(view.text_session(), None);
    press_and_release_at(&mut view, search);
    let caret_rect = view.text_session().and_then(|session| session.caret_rect);
    let session = TextSession {
        id: SessionId(1),
        presses: FieldPresses(0),
        hints: TextHints {
            action: Some(TextAction::Search),
            purpose: TextPurpose::Url,
            capitalization: Capitalization::Sentences,
        },
        multiline: false,
        text: FieldText::Surrounding(SurroundingText::at_end("")),
        caret_rect,
    };
    assert_eq!(view.text_session(), Some(session.clone()));
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(seen.get(), Some(session));
    press_and_release_at(&mut view, search);
    let pressed = view.text_session().required("a text session")?;
    assert_eq!(
        (pressed.id, pressed.presses),
        (SessionId(1), FieldPresses(1))
    );
    press_and_release_at(&mut view, plain);
    let plain_session = view.text_session().required("a text session")?;
    assert_eq!(
        (plain_session.id, plain_session.presses, plain_session.hints),
        (SessionId(2), FieldPresses(0), TextHints::default())
    );
    press_and_release_at(&mut view, Point::new(450.dp(), 280.dp()));
    assert_eq!(view.text_session(), None);
    press_and_release_at(&mut view, plain);
    assert_eq!(
        view.text_session().required("a text session")?.id,
        SessionId(3)
    );
    view.input(key(Key::Tab, false));
    let secret = view.text_session().required("a text session")?;
    assert_eq!(
        (secret.id, &secret.text),
        (SessionId(4), &FieldText::Protected)
    );
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(seen.get(), Some(secret));
    Ok(())
}

#[test]
fn a_session_has_the_text_of_the_field_with_its_cursor_and_anchor() -> TestResult {
    let mut scene = Scene::default();
    let FieldsFixture { mut view, .. } = fields(&mut scene)?;
    let search = view.tagged_center(&"search")?;
    press_and_release_at(&mut view, search);
    view.input(InputEvent::Text("hello".into()));
    let surrounding = |view: &View| view.text_session().map(|session| session.text);
    let text = |cursor, anchor| {
        SurroundingText::new("hello".into(), cursor, anchor).map(FieldText::Surrounding)
    };
    assert_eq!(surrounding(&view), Some(text(5, 5)?));
    view.input(key(Key::Left, false));
    assert_eq!(surrounding(&view), Some(text(4, 4)?));
    view.input(key(Key::Left, true));
    assert_eq!(surrounding(&view), Some(text(3, 4)?));
    Ok(())
}

fn caret_rect(view: &View) -> Result<Rect, TestError> {
    (view.text_session())
        .and_then(|session| session.caret_rect)
        .required("the caret rectangle of a text session")
}

#[test]
fn the_caret_rectangle_of_a_session_lies_at_the_cursor_of_the_field_in_the_window() -> TestResult {
    let mut scene = Scene::default();
    let FieldsFixture { mut view, .. } = fields(&mut scene)?;
    let bounds = view.tagged_bounds(&"plain")?;
    press_and_release(&mut view, &"plain")?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let empty = caret_rect(&view)?;
    assert!(bounds.contains(empty.origin()));
    assert_eq!(empty.height, default_line_height(&view));
    view.input(InputEvent::Text("hello".into()));
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    let typed = caret_rect(&view)?;
    assert_eq!(typed.x, empty.x + default_text_width(&view, "hello"));
    assert_eq!((typed.y, typed.height), (empty.y, empty.height));
    view.input(key(Key::Left, false));
    advance(&mut scene, &mut view, WINDOW_SIZE, 32)?;
    assert_eq!(
        caret_rect(&view)?.x,
        empty.x + default_text_width(&view, "hell")
    );
    Ok(())
}

#[test]
fn the_caret_rectangle_follows_a_field_that_scrolls_with_its_container() -> TestResult {
    let list = ScrollState::new(Axis::Vertical);
    let scrolled = list.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.scroll(
            scrolled.clone(),
            Modifier::new().size(200.dp(), 100.dp()),
            |ui| {
                ui.spacer(200.dp(), 50.dp(), Modifier::new());
                ui.text_input(
                    "",
                    TextFieldOptions::default(),
                    Modifier::new().tag("field").then(sized()),
                    |_| {},
                );
                ui.spacer(200.dp(), 200.dp(), Modifier::new());
            },
        );
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    press_and_release(&mut view, &"field")?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    let before = caret_rect(&view)?;
    list.jump_to(30.dp());
    advance(&mut scene, &mut view, WINDOW_SIZE, 32)?;
    let after = caret_rect(&view)?;
    assert_eq!((after.x, after.y), (before.x, before.y - 30.dp()));
    Ok(())
}

#[test]
fn between_frames_the_caret_rectangle_lies_where_an_animated_offset_shows_the_field() -> TestResult
{
    use crate::animation::Animation;
    use std::time::Duration;
    let offset = Animation::new(Point::new(0.dp(), 0.dp()))?;
    let animation = offset.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.text_input(
            "",
            TextFieldOptions::default(),
            Modifier::new()
                .animated_offset(animation.clone())
                .tag("field")
                .then(sized()),
            |_| {},
        );
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    press_and_release(&mut view, &"field")?;
    offset.animate_to(
        Point::new(100.dp(), 0.dp()),
        crate::spring!(Duration::from_millis(450), 0.85),
    )?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 100)?;
    let painted = caret_rect(&view)?;
    view.record_presentation(Duration::from_millis(300));
    view.input(InputEvent::Modifiers(InputModifiers::default()));
    let presented = caret_rect(&view)?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 300)?;
    let repainted = caret_rect(&view)?;
    assert!(repainted.x > painted.x);
    assert_eq!(presented, repainted);
    Ok(())
}
