// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn keys_reach_the_surface_only_while_the_page_is_focused() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    assert_eq!(
        hosting.key("KeyA", "a", KeyPhase::Pressed)?,
        (Vec::new(), DefaultAction::Run)
    );
    assert_eq!(
        seen(hosting.host.change_focus(true)),
        [Seen::Device(DeviceEvent::KeyboardFocus {
            keyboard: KEYBOARD,
            surface: Some(surface)
        })]
    );
    assert_eq!(
        hosting.key("KeyA", "a", KeyPhase::Pressed)?,
        (
            vec![pressed_key(30, Key::Character('a'), Some("a"), 0)],
            DefaultAction::Prevent
        )
    );
    assert_eq!(
        seen(hosting.host.change_focus(false)),
        [Seen::Device(DeviceEvent::KeyboardFocus {
            keyboard: KEYBOARD,
            surface: None
        })]
    );
    assert_eq!(hosting.key("KeyA", "a", KeyPhase::Released)?.0, []);
    Ok(())
}

#[test]
fn a_page_focused_before_the_surface_focuses_it_once_shown() -> TestResult {
    let mut hosting = Hosting::laid_out()?;
    let surface = hosting.surface;
    assert_eq!(seen(hosting.host.change_focus(true)), []);
    let created = hosting.request(create(surface, window_role(WindowPlacement::Windowed)))?;
    assert_eq!(
        created.last(),
        Some(&Seen::Device(DeviceEvent::KeyboardFocus {
            keyboard: KEYBOARD,
            surface: Some(surface)
        }))
    );
    Ok(())
}

#[test]
fn a_held_key_repeats_and_releases_once() -> TestResult {
    let mut hosting = Hosting::focused()?;
    assert_eq!(
        hosting.key("Enter", "Enter", KeyPhase::Repeated)?.0,
        [pressed_key(28, Key::Enter, None, 0)]
    );
    let repeated = Seen::Device(DeviceEvent::Key {
        keyboard: KEYBOARD,
        code: 28,
        stroke: KeyStroke {
            key: Some(Key::Enter),
            text: None,
        },
        action: KeyAction::Repeated,
    });
    assert_eq!(
        hosting.key("Enter", "Enter", KeyPhase::Repeated)?,
        (vec![repeated], DefaultAction::Prevent)
    );
    let released = Seen::Device(DeviceEvent::Key {
        keyboard: KEYBOARD,
        code: 28,
        stroke: KeyStroke {
            key: Some(Key::Enter),
            text: None,
        },
        action: KeyAction::Released,
    });
    assert_eq!(
        hosting.key("Enter", "Enter", KeyPhase::Released)?.0,
        [released]
    );
    assert_eq!(hosting.key("Enter", "Enter", KeyPhase::Released)?.0, []);
    Ok(())
}

#[test]
fn changed_modifiers_are_reported_before_the_key_and_reset_on_blur() -> TestResult {
    let mut hosting = Hosting::focused()?;
    let shift = KeyboardModifiers::new([KeyboardModifier::Shift]);
    let shifted = InputModifiers {
        shift: true,
        ..InputModifiers::default()
    };
    assert_eq!(
        hosting.key_with("KeyA", "A", shift, KeyPhase::Pressed)?.0,
        [
            Seen::Device(DeviceEvent::Modifiers {
                keyboard: KEYBOARD,
                modifiers: shifted
            }),
            pressed_key(30, Key::Character('A'), Some("A"), 0),
        ]
    );
    assert_eq!(
        seen(hosting.host.change_focus(false)),
        [
            Seen::Device(DeviceEvent::Modifiers {
                keyboard: KEYBOARD,
                modifiers: InputModifiers::default()
            }),
            Seen::Device(DeviceEvent::KeyboardFocus {
                keyboard: KEYBOARD,
                surface: None
            }),
        ]
    );
    Ok(())
}

#[test]
fn browser_shortcuts_keep_their_browser_action_while_app_shortcuts_are_prevented() -> TestResult {
    let mut hosting = Hosting::focused()?;
    let control = KeyboardModifiers::new([KeyboardModifier::Control]);
    assert_eq!(
        hosting.key_with("KeyT", "t", control, KeyPhase::Pressed)?.1,
        DefaultAction::Run
    );
    assert_eq!(
        hosting.key_with("KeyA", "a", control, KeyPhase::Pressed)?.1,
        DefaultAction::Prevent
    );
    assert_eq!(
        hosting.key("F5", "F5", KeyPhase::Pressed)?.1,
        DefaultAction::Run
    );
    assert_eq!(
        hosting.key("F3", "F3", KeyPhase::Pressed)?.1,
        DefaultAction::Prevent
    );
    assert_eq!(
        hosting.key("Tab", "Tab", KeyPhase::Pressed)?.1,
        DefaultAction::Prevent
    );
    Ok(())
}

#[test]
fn a_key_without_a_known_code_is_left_to_the_browser() -> TestResult {
    let mut hosting = Hosting::focused()?;
    assert_eq!(
        hosting.key("Lang9", "Unidentified", KeyPhase::Pressed)?,
        (Vec::new(), DefaultAction::Run)
    );
    Ok(())
}

#[test]
fn typing_into_an_open_text_session_is_left_to_the_textarea() -> TestResult {
    let mut hosting = Hosting::focused()?;
    assert_eq!(hosting.open_text_session()?.len(), 3);
    assert_eq!(
        hosting.key("KeyA", "a", KeyPhase::Pressed)?,
        (Vec::new(), DefaultAction::Run)
    );
    assert_eq!(
        hosting.key("KeyA", "Process", KeyPhase::Pressed)?,
        (Vec::new(), DefaultAction::Run)
    );
    let handling = hosting.host.key(&KeyboardInput {
        code: "Backspace".to_owned(),
        key: "Backspace".to_owned(),
        modifiers: KeyboardModifiers::default(),
        phase: KeyPhase::Pressed,
        composing: true,
    })?;
    assert_eq!(seen(handling.outputs), []);
    assert_eq!(
        hosting.key("ArrowLeft", "ArrowLeft", KeyPhase::Pressed)?,
        (
            vec![pressed_key(105, Key::Left, None, 0)],
            DefaultAction::Prevent
        )
    );
    Ok(())
}

#[test]
fn a_key_held_before_a_text_session_opens_is_released_while_typing() -> TestResult {
    let mut hosting = Hosting::focused()?;
    assert_eq!(
        hosting.key("KeyA", "a", KeyPhase::Pressed)?.0,
        [pressed_key(30, Key::Character('a'), Some("a"), 0)]
    );
    assert_eq!(hosting.open_text_session()?.len(), 3);
    assert_eq!(
        hosting.key("KeyA", "a", KeyPhase::Released)?,
        (
            vec![released_key(30, Some(Key::Character('a')), Some("a"))],
            DefaultAction::Run
        )
    );
    assert_eq!(hosting.key("KeyA", "a", KeyPhase::Released)?.0, []);
    Ok(())
}

#[test]
fn a_held_key_and_its_modifier_are_released_during_a_composition() -> TestResult {
    let mut hosting = Hosting::focused()?;
    let shift = KeyboardModifiers::new([KeyboardModifier::Shift]);
    let shifted = InputModifiers {
        shift: true,
        ..InputModifiers::default()
    };
    assert_eq!(
        hosting
            .key_with("ShiftLeft", "Shift", shift, KeyPhase::Pressed)?
            .0,
        [
            modifiers_now(shifted),
            Seen::Device(DeviceEvent::Key {
                keyboard: KEYBOARD,
                code: 42,
                stroke: KeyStroke {
                    key: None,
                    text: None
                },
                action: KeyAction::Pressed(InputSerial(0)),
            }),
        ]
    );
    assert_eq!(hosting.open_text_session()?.len(), 3);
    let composing = |code: &str, modifiers, phase| KeyboardInput {
        code: code.to_owned(),
        key: "Process".to_owned(),
        modifiers,
        phase,
        composing: true,
    };
    assert_eq!(
        hosting.key_input(&composing("KeyK", shift, KeyPhase::Pressed))?,
        (Vec::new(), DefaultAction::Run)
    );
    assert_eq!(
        hosting.key_input(&composing("KeyK", shift, KeyPhase::Released))?,
        (Vec::new(), DefaultAction::Run)
    );
    assert_eq!(
        hosting.key_input(&composing(
            "ShiftLeft",
            KeyboardModifiers::default(),
            KeyPhase::Released
        ))?,
        (
            vec![
                modifiers_now(InputModifiers::default()),
                released_key(42, None, None),
            ],
            DefaultAction::Run
        )
    );
    Ok(())
}

#[test]
fn a_modifier_beyond_the_shortcut_modifier_keeps_a_letter_from_arriving_as_typed_text() -> TestResult
{
    let mut hosting = Hosting::focused()?;
    let meta = KeyboardModifiers::new([KeyboardModifier::Meta]);
    let unread = Seen::Device(DeviceEvent::Key {
        keyboard: KEYBOARD,
        code: 30,
        stroke: KeyStroke {
            key: None,
            text: None,
        },
        action: KeyAction::Pressed(InputSerial(0)),
    });
    assert_eq!(
        hosting.key_with("KeyA", "a", meta, KeyPhase::Pressed)?,
        (vec![unread], DefaultAction::Run)
    );
    Ok(())
}

#[test]
fn releasing_one_of_two_held_meta_keys_keeps_the_keys_pressed_with_meta() -> TestResult {
    let mut hosting = Hosting::focused_with(ShortcutModifier::Meta)?;
    let meta = KeyboardModifiers::new([KeyboardModifier::Meta]);
    assert_eq!(
        hosting
            .key_with("MetaLeft", "Meta", meta, KeyPhase::Pressed)?
            .0
            .len(),
        2
    );
    assert_eq!(
        hosting
            .key_with("MetaRight", "Meta", meta, KeyPhase::Pressed)?
            .0
            .len(),
        1
    );
    assert_eq!(
        hosting
            .key_with("KeyZ", "z", meta, KeyPhase::Pressed)?
            .0
            .len(),
        1
    );
    assert_eq!(
        hosting
            .key_with("MetaLeft", "Meta", meta, KeyPhase::Released)?
            .0,
        [released_key(125, None, None)]
    );
    assert_eq!(
        hosting.key("MetaRight", "Meta", KeyPhase::Released)?.0,
        [
            modifiers_now(InputModifiers::default()),
            released_key(126, None, None),
            released_key(44, Some(Key::Character('z')), Some("z")),
        ]
    );
    Ok(())
}

#[test]
fn releasing_meta_releases_the_keys_whose_keyup_the_browser_lost_while_meta_was_held() -> TestResult
{
    let mut hosting = Hosting::focused_with(ShortcutModifier::Meta)?;
    let meta = KeyboardModifiers::new([KeyboardModifier::Meta]);
    let command = InputModifiers {
        control: true,
        ..InputModifiers::default()
    };
    assert_eq!(
        hosting
            .key_with("MetaLeft", "Meta", meta, KeyPhase::Pressed)?
            .0,
        [
            modifiers_now(command),
            Seen::Device(DeviceEvent::Key {
                keyboard: KEYBOARD,
                code: 125,
                stroke: KeyStroke {
                    key: None,
                    text: None
                },
                action: KeyAction::Pressed(InputSerial(0)),
            }),
        ]
    );
    assert_eq!(
        hosting
            .key_with("ShiftLeft", "Shift", meta, KeyPhase::Pressed)?
            .0
            .len(),
        1
    );
    assert_eq!(
        hosting.key_with("KeyZ", "z", meta, KeyPhase::Pressed)?.0,
        [pressed_key(44, Key::Character('z'), Some("z"), 2)]
    );
    assert_eq!(
        hosting
            .key_with("ShiftLeft", "Shift", meta, KeyPhase::Released)?
            .0,
        [released_key(42, None, None)]
    );
    assert_eq!(
        hosting.key("MetaLeft", "Meta", KeyPhase::Released)?.0,
        [
            modifiers_now(InputModifiers::default()),
            released_key(125, None, None),
            released_key(44, Some(Key::Character('z')), Some("z")),
        ]
    );
    assert_eq!(hosting.key("KeyZ", "z", KeyPhase::Released)?.0, []);
    Ok(())
}
