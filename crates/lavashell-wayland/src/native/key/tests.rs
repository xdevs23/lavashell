// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_platform::InputSerial;
use std::num::NonZeroU32;

fn resolved(keysym: Keysym, text: Option<&str>) -> KeyStroke {
    stroke(KeyEvent {
        time: 0,
        raw_code: 0,
        keysym,
        utf8: text.map(str::to_owned),
    })
}

#[test]
fn the_left_tab_resolves_to_tab() {
    assert_eq!(resolved(Keysym::ISO_Left_Tab, None).key, Some(Key::Tab));
}

#[test]
fn a_printable_keysym_resolves_to_its_character_with_the_typed_text() {
    let expected = KeyStroke {
        key: Some(Key::Character('a')),
        text: Some("a".to_owned()),
    };
    assert_eq!(resolved(Keysym::a, Some("a")), expected);
}

#[test]
fn composed_text_without_a_keysym_resolves_to_a_stroke_without_a_key_carrying_all_of_it() {
    for typed in ["ae", "fi", "e\u{301}", "👨‍👩‍👧‍👦"] {
        let expected = KeyStroke {
            key: None,
            text: Some(typed.to_owned()),
        };
        assert_eq!(
            resolved(Keysym::NoSymbol, Some(typed)),
            expected,
            "{typed:?}"
        );
    }
}

#[test]
fn a_repeated_key_carries_its_evdev_code_and_its_repeat() {
    let event = KeyEvent {
        time: 0,
        raw_code: 30,
        keysym: Keysym::a,
        utf8: Some("a".to_owned()),
    };
    let expected = DeviceEvent::Key {
        keyboard: KeyboardDevice(3),
        code: 30,
        stroke: KeyStroke {
            key: Some(Key::Character('a')),
            text: Some("a".to_owned()),
        },
        action: KeyAction::Repeated,
    };
    let translated = key_event(KeyboardDevice(3), event, KeyAction::Repeated);
    assert_eq!(translated, expected);
}

#[test]
fn a_pressed_key_carries_the_serial_of_its_key_event() {
    let event = KeyEvent {
        time: 0,
        raw_code: 57,
        keysym: Keysym::space,
        utf8: Some(" ".to_owned()),
    };
    let expected = DeviceEvent::Key {
        keyboard: KeyboardDevice(3),
        code: 57,
        stroke: KeyStroke {
            key: Some(Key::Space),
            text: Some(" ".to_owned()),
        },
        action: KeyAction::Pressed(InputSerial(4_000_000_000)),
    };
    assert_eq!(
        key_press_event(KeyboardDevice(3), 4_000_000_000, event),
        expected
    );
}

#[test]
fn the_repeat_rate_becomes_the_interval_between_two_repeats() -> Result<(), TestError> {
    let info = RepeatInfo::Repeat {
        rate: NonZeroU32::try_from(25_u32)?,
        delay: 600,
    };
    let expected = KeyRepeat::new(Duration::from_millis(600), Duration::from_millis(40));
    assert_eq!(key_repeat(info), expected);
    assert_eq!(key_repeat(RepeatInfo::Disable), None);
    Ok(())
}

#[test]
fn every_function_key_insert_and_menu_resolve_to_their_named_keys_without_text() {
    let named = [
        (Keysym::F1, Key::F1),
        (Keysym::F2, Key::F2),
        (Keysym::F3, Key::F3),
        (Keysym::F4, Key::F4),
        (Keysym::F5, Key::F5),
        (Keysym::F6, Key::F6),
        (Keysym::F7, Key::F7),
        (Keysym::F8, Key::F8),
        (Keysym::F9, Key::F9),
        (Keysym::F10, Key::F10),
        (Keysym::F11, Key::F11),
        (Keysym::F12, Key::F12),
        (Keysym::Insert, Key::Insert),
        (Keysym::Menu, Key::Menu),
    ];
    for (keysym, key) in named {
        let expected = KeyStroke {
            key: Some(key),
            text: None,
        };
        assert_eq!(resolved(keysym, None), expected, "{keysym:?}");
    }
}

#[test]
fn a_keypad_key_without_num_lock_resolves_to_the_stroke_of_the_main_key_it_repeats() {
    let repeated = [
        (Keysym::KP_Home, Keysym::Home, Key::Home, None),
        (Keysym::KP_End, Keysym::End, Key::End, None),
        (Keysym::KP_Left, Keysym::Left, Key::Left, None),
        (Keysym::KP_Right, Keysym::Right, Key::Right, None),
        (Keysym::KP_Up, Keysym::Up, Key::Up, None),
        (Keysym::KP_Down, Keysym::Down, Key::Down, None),
        (Keysym::KP_Page_Up, Keysym::Page_Up, Key::PageUp, None),
        (Keysym::KP_Page_Down, Keysym::Page_Down, Key::PageDown, None),
        (Keysym::KP_Insert, Keysym::Insert, Key::Insert, None),
        (Keysym::KP_Delete, Keysym::Delete, Key::Delete, None),
        (Keysym::KP_Enter, Keysym::Return, Key::Enter, Some("\r")),
        (Keysym::KP_Tab, Keysym::Tab, Key::Tab, Some("\t")),
        (Keysym::KP_Space, Keysym::space, Key::Space, Some(" ")),
    ];
    for (keypad, main, key, text) in repeated {
        let expected = KeyStroke {
            key: Some(key),
            text: text.map(str::to_owned),
        };
        assert_eq!(resolved(keypad, text), expected, "{keypad:?}");
        assert_eq!(resolved(keypad, text), resolved(main, text), "{keypad:?}");
    }
}

#[test]
fn a_keypad_digit_with_num_lock_resolves_to_its_character_with_the_typed_digit() {
    let digits = [
        (Keysym::KP_0, '0'),
        (Keysym::KP_1, '1'),
        (Keysym::KP_2, '2'),
        (Keysym::KP_3, '3'),
        (Keysym::KP_4, '4'),
        (Keysym::KP_5, '5'),
        (Keysym::KP_6, '6'),
        (Keysym::KP_7, '7'),
        (Keysym::KP_8, '8'),
        (Keysym::KP_9, '9'),
    ];
    for (keysym, digit) in digits {
        let typed = digit.to_string();
        let expected = KeyStroke {
            key: Some(Key::Character(digit)),
            text: Some(typed.clone()),
        };
        assert_eq!(resolved(keysym, Some(&typed)), expected, "{keysym:?}");
    }
}
