// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::keyboard::KeyStroke;

const NAMED_KEYS: [Key; 14] = [
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::F10,
    Key::F11,
    Key::F12,
    Key::Insert,
    Key::Menu,
];

const HELD_MODIFIERS: [InputModifiers; 6] = [
    InputModifiers {
        control: false,
        shift: false,
        alt: false,
    },
    InputModifiers {
        control: true,
        shift: false,
        alt: false,
    },
    InputModifiers {
        control: false,
        shift: true,
        alt: false,
    },
    InputModifiers {
        control: false,
        shift: false,
        alt: true,
    },
    InputModifiers {
        control: true,
        shift: true,
        alt: false,
    },
    InputModifiers {
        control: true,
        shift: true,
        alt: true,
    },
];

fn press(view: &mut View, key: Key, modifiers: InputModifiers) -> TestResult {
    let stroke = KeyStroke {
        key: Some(key),
        text: None,
    };
    view.input(InputEvent::from_key_press(stroke, modifiers).required("a key press")?);
    Ok(())
}

fn shortcut_held_with(key: Key, modifiers: InputModifiers) -> Shortcut {
    Shortcut {
        key,
        control: modifiers.control,
        shift: modifiers.shift,
        alt: modifiers.alt,
    }
}

#[test]
fn function_insert_and_menu_keys_reach_the_key_handler_of_a_field_and_leave_its_text() -> TestResult
{
    let value = State::new("typed".to_owned());
    let state = value.clone();
    let heard = State::new(Vec::new());
    let hearing = heard.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let state = state.clone();
        let hearing = hearing.clone();
        ui.text_input(
            state.get(),
            TextFieldOptions::default(),
            Modifier::new()
                .on_key(move |shortcut| {
                    hearing.update(|heard| heard.push(shortcut));
                    false
                })
                .size(100.dp(), 30.dp()),
            move |v| state.set(v),
        );
    });
    let window = Viewport::new(Size::new(200.dp(), 100.dp()), Density::ONE);
    advance_with(&mut scene, &mut view, window, &mut Metrics)?;
    press_and_release_at(&mut view, Point::new(4.dp(), 4.dp()));
    let mut expected = Vec::new();
    for modifiers in HELD_MODIFIERS {
        for key in NAMED_KEYS {
            press(&mut view, key, modifiers)?;
            expected.push(shortcut_held_with(key, modifiers));
        }
    }
    assert_eq!(heard.get(), expected);
    assert_eq!(value.get(), "typed");
    Ok(())
}

#[test]
fn a_shortcut_bound_to_a_function_insert_or_menu_key_runs_only_with_its_modifiers() -> TestResult {
    let ran = State::new(Vec::new());
    let running = ran.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        for key in NAMED_KEYS {
            let running = running.clone();
            let bound = Shortcut::control(key).shift();
            ui.on_shortcut(bound, move || running.update(|ran| ran.push(bound)));
        }
    });
    let window = Viewport::new(Size::new(200.dp(), 100.dp()), Density::ONE);
    advance_with(&mut scene, &mut view, window, &mut Metrics)?;
    let mut expected = Vec::new();
    for modifiers in HELD_MODIFIERS {
        for key in NAMED_KEYS {
            press(&mut view, key, modifiers)?;
            let held = shortcut_held_with(key, modifiers);
            if held == Shortcut::control(key).shift() {
                expected.push(held);
            }
        }
    }
    assert_eq!(ran.get(), expected);
    Ok(())
}
