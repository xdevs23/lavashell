// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::FlagSet;

fn input(code: &str, key: &str, modifiers: &[KeyboardModifier]) -> KeyboardInput {
    KeyboardInput {
        code: code.to_owned(),
        key: key.to_owned(),
        modifiers: KeyboardModifiers::new(modifiers.iter().copied()),
        phase: KeyPhase::Pressed,
        composing: false,
    }
}

fn stroke(key: Option<Key>, text: Option<&str>) -> KeyStroke {
    KeyStroke {
        key,
        text: text.map(str::to_owned),
    }
}

#[test]
fn each_physical_key_code_names_the_linux_key_at_the_same_place() {
    let expected = [
        ("Escape", 1),
        ("Digit1", 2),
        ("Digit0", 11),
        ("Backspace", 14),
        ("Tab", 15),
        ("KeyQ", 16),
        ("KeyP", 25),
        ("Enter", 28),
        ("ControlLeft", 29),
        ("KeyA", 30),
        ("KeyL", 38),
        ("Backquote", 41),
        ("ShiftLeft", 42),
        ("Backslash", 43),
        ("KeyZ", 44),
        ("KeyM", 50),
        ("Slash", 53),
        ("ShiftRight", 54),
        ("NumpadMultiply", 55),
        ("AltLeft", 56),
        ("Space", 57),
        ("CapsLock", 58),
        ("F1", 59),
        ("F10", 68),
        ("NumLock", 69),
        ("Numpad7", 71),
        ("Numpad0", 82),
        ("NumpadDecimal", 83),
        ("IntlBackslash", 86),
        ("F11", 87),
        ("F12", 88),
        ("NumpadEnter", 96),
        ("ControlRight", 97),
        ("AltRight", 100),
        ("Home", 102),
        ("ArrowUp", 103),
        ("ArrowLeft", 105),
        ("ArrowRight", 106),
        ("ArrowDown", 108),
        ("Delete", 111),
        ("AudioVolumeMute", 113),
        ("Pause", 119),
        ("MetaLeft", 125),
        ("MetaRight", 126),
        ("ContextMenu", 127),
        ("MediaPlayPause", 164),
        ("F13", 183),
        ("F24", 194),
        ("Fn", 464),
    ];
    for (code, linux) in expected {
        assert_eq!(linux_key_code(code), Some(linux), "{code}");
    }
}

const MAPPED_CODES: &[&str] = &[
    "Backquote",
    "Backslash",
    "BracketLeft",
    "BracketRight",
    "Comma",
    "Digit0",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "Equal",
    "IntlBackslash",
    "IntlRo",
    "IntlYen",
    "KeyA",
    "KeyB",
    "KeyC",
    "KeyD",
    "KeyE",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyI",
    "KeyJ",
    "KeyK",
    "KeyL",
    "KeyM",
    "KeyN",
    "KeyO",
    "KeyP",
    "KeyQ",
    "KeyR",
    "KeyS",
    "KeyT",
    "KeyU",
    "KeyV",
    "KeyW",
    "KeyX",
    "KeyY",
    "KeyZ",
    "Minus",
    "Period",
    "Quote",
    "Semicolon",
    "Slash",
    "AltLeft",
    "AltRight",
    "Backspace",
    "CapsLock",
    "ContextMenu",
    "ControlLeft",
    "ControlRight",
    "Enter",
    "MetaLeft",
    "MetaRight",
    "ShiftLeft",
    "ShiftRight",
    "Space",
    "Tab",
    "Convert",
    "KanaMode",
    "Lang1",
    "Lang2",
    "Lang3",
    "Lang4",
    "Lang5",
    "NonConvert",
    "Delete",
    "End",
    "Help",
    "Home",
    "Insert",
    "PageDown",
    "PageUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "NumLock",
    "Numpad0",
    "Numpad1",
    "Numpad2",
    "Numpad3",
    "Numpad4",
    "Numpad5",
    "Numpad6",
    "Numpad7",
    "Numpad8",
    "Numpad9",
    "NumpadAdd",
    "NumpadComma",
    "NumpadDecimal",
    "NumpadDivide",
    "NumpadEnter",
    "NumpadEqual",
    "NumpadMultiply",
    "NumpadParenLeft",
    "NumpadParenRight",
    "NumpadSubtract",
    "Escape",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
    "Fn",
    "PrintScreen",
    "ScrollLock",
    "Pause",
    "BrowserBack",
    "BrowserFavorites",
    "BrowserForward",
    "BrowserHome",
    "BrowserRefresh",
    "BrowserSearch",
    "BrowserStop",
    "Eject",
    "LaunchApp1",
    "LaunchApp2",
    "LaunchMail",
    "MediaPlayPause",
    "MediaStop",
    "MediaTrackNext",
    "MediaTrackPrevious",
    "MediaPlay",
    "MediaPause",
    "MediaRecord",
    "MediaRewind",
    "MediaFastForward",
    "Power",
    "Sleep",
    "WakeUp",
    "AudioVolumeDown",
    "AudioVolumeMute",
    "AudioVolumeUp",
    "Again",
    "Copy",
    "Cut",
    "Find",
    "Open",
    "Paste",
    "Props",
    "Select",
    "Undo",
];

#[test]
fn physical_key_codes_never_share_a_linux_key() {
    let mut linux: Vec<u32> = MAPPED_CODES
        .iter()
        .filter_map(|code| linux_key_code(code))
        .collect();
    assert_eq!(linux.len(), MAPPED_CODES.len());
    linux.sort_unstable();
    linux.dedup();
    assert_eq!(linux.len(), MAPPED_CODES.len());
}

#[test]
fn a_code_the_browser_could_not_identify_names_no_linux_key() {
    for code in ["", "Unidentified", "keya", "BrightnessUp", "Key A"] {
        assert_eq!(linux_key_code(code), None, "{code:?}");
    }
    let unknown = input("Unidentified", "a", &[]);
    assert_eq!(unknown.translate(ShortcutModifier::Control), None);
}

#[test]
fn a_printable_key_value_types_its_text_and_names_a_single_character() {
    assert_eq!(
        key_stroke("a"),
        stroke(Some(Key::Character('a')), Some("a"))
    );
    assert_eq!(
        key_stroke("A"),
        stroke(Some(Key::Character('A')), Some("A"))
    );
    assert_eq!(
        key_stroke("é"),
        stroke(Some(Key::Character('é')), Some("é"))
    );
    assert_eq!(
        key_stroke("🙂"),
        stroke(Some(Key::Character('🙂')), Some("🙂"))
    );
    assert_eq!(key_stroke(" "), stroke(Some(Key::Space), Some(" ")));
    assert_eq!(key_stroke("é́"), stroke(None, Some("é́")));
}

#[test]
fn a_named_key_value_names_its_key_without_text() {
    let named = [
        ("Tab", Key::Tab),
        ("Enter", Key::Enter),
        ("Backspace", Key::Backspace),
        ("Insert", Key::Insert),
        ("Delete", Key::Delete),
        ("Escape", Key::Escape),
        ("ContextMenu", Key::Menu),
        ("ArrowLeft", Key::Left),
        ("ArrowRight", Key::Right),
        ("ArrowUp", Key::Up),
        ("ArrowDown", Key::Down),
        ("PageUp", Key::PageUp),
        ("PageDown", Key::PageDown),
        ("Home", Key::Home),
        ("End", Key::End),
        ("F1", Key::F1),
        ("F12", Key::F12),
    ];
    for (value, key) in named {
        assert_eq!(key_stroke(value), stroke(Some(key), None), "{value}");
    }
}

#[test]
fn a_named_key_value_without_a_lavashell_key_neither_names_a_key_nor_types_text() {
    for value in [
        "Shift",
        "Control",
        "Alt",
        "AltGraph",
        "Meta",
        "CapsLock",
        "Dead",
        "Process",
        "Unidentified",
        "Compose",
        "F13",
        "MediaPlayPause",
        "",
    ] {
        assert_eq!(key_stroke(value), stroke(None, None), "{value:?}");
    }
}

#[test]
fn control_is_the_shortcut_modifier_where_control_makes_shortcuts() {
    let held = |modifiers: &[KeyboardModifier], types_text| {
        KeyboardModifiers::new(modifiers.iter().copied())
            .input_modifiers(ShortcutModifier::Control, types_text)
    };
    let control_shift = held(&[KeyboardModifier::Control, KeyboardModifier::Shift], true);
    assert_eq!(
        control_shift,
        InputModifiers {
            control: true,
            shift: true,
            alt: false
        }
    );
    assert_eq!(
        held(&[KeyboardModifier::Meta], false),
        InputModifiers::default()
    );
    assert!(held(&[KeyboardModifier::Alt], true).alt);
}

#[test]
fn meta_is_the_shortcut_modifier_and_option_types_where_meta_makes_shortcuts() {
    let held = |modifiers: &[KeyboardModifier], types_text| {
        KeyboardModifiers::new(modifiers.iter().copied())
            .input_modifiers(ShortcutModifier::Meta, types_text)
    };
    assert!(held(&[KeyboardModifier::Meta], true).control);
    assert_eq!(
        held(&[KeyboardModifier::Control], false),
        InputModifiers::default()
    );
    assert!(!held(&[KeyboardModifier::Alt], true).alt);
    assert!(held(&[KeyboardModifier::Alt], false).alt);
}

#[test]
fn alt_graph_types_text_instead_of_holding_control_and_alt() {
    let modifiers = KeyboardModifiers::new([
        KeyboardModifier::Control,
        KeyboardModifier::Alt,
        KeyboardModifier::AltGraph,
    ]);
    let held = modifiers.input_modifiers(ShortcutModifier::Control, true);
    assert_eq!(held, InputModifiers::default());
}

#[test]
fn a_translated_key_carries_the_linux_code_its_stroke_and_its_modifiers() {
    let translated =
        input("KeyC", "c", &[KeyboardModifier::Control]).translate(ShortcutModifier::Control);
    assert_eq!(
        translated,
        Some(TranslatedKey {
            code: 46,
            stroke: stroke(Some(Key::Character('c')), Some("c")),
            modifiers: InputModifiers {
                control: true,
                shift: false,
                alt: false
            },
            keyup: Keyup::Reported,
        })
    );
}

fn default_action_in(
    shortcut: ShortcutModifier,
    code: &str,
    key: &str,
    modifiers: &[KeyboardModifier],
) -> Option<DefaultAction> {
    (input(code, key, modifiers).translate(shortcut)).map(|key| key.default_action())
}

#[test]
fn browser_tab_window_reload_developer_tool_and_clipboard_shortcuts_keep_their_browser_action() {
    let control = [KeyboardModifier::Control];
    let control_shift = [KeyboardModifier::Control, KeyboardModifier::Shift];
    let browser_runs = |code, key, modifiers: &[KeyboardModifier]| {
        default_action_in(ShortcutModifier::Control, code, key, modifiers)
    };
    for (code, key) in [
        ("KeyT", "t"),
        ("KeyW", "w"),
        ("KeyN", "n"),
        ("KeyR", "r"),
        ("KeyC", "c"),
        ("KeyX", "x"),
        ("KeyV", "v"),
        ("Tab", "Tab"),
        ("PageUp", "PageUp"),
        ("PageDown", "PageDown"),
    ] {
        assert_eq!(
            browser_runs(code, key, &control),
            Some(DefaultAction::Run),
            "{key}"
        );
    }
    for (code, key) in [
        ("KeyT", "T"),
        ("KeyW", "W"),
        ("KeyN", "N"),
        ("KeyR", "R"),
        ("KeyI", "I"),
        ("KeyJ", "J"),
        ("KeyV", "V"),
        ("Tab", "Tab"),
    ] {
        assert_eq!(
            browser_runs(code, key, &control_shift),
            Some(DefaultAction::Run),
            "shift {key}"
        );
    }
    for key in ["F5", "F11", "F12"] {
        assert_eq!(
            browser_runs(key, key, &[]),
            Some(DefaultAction::Run),
            "{key}"
        );
    }
}

#[test]
fn the_meta_shortcut_modifier_keeps_the_browser_action_of_the_same_shortcuts() {
    let command = [KeyboardModifier::Meta];
    let mac = |code, key, modifiers: &[KeyboardModifier]| {
        default_action_in(ShortcutModifier::Meta, code, key, modifiers)
    };
    assert_eq!(mac("KeyT", "t", &command), Some(DefaultAction::Run));
    assert_eq!(mac("KeyV", "v", &command), Some(DefaultAction::Run));
    assert_eq!(mac("KeyA", "a", &command), Some(DefaultAction::Prevent));
    assert_eq!(
        mac("KeyT", "t", &[KeyboardModifier::Control]),
        Some(DefaultAction::Run)
    );
}

#[test]
fn app_shortcuts_typed_text_editing_and_other_function_keys_stay_with_lavashell() {
    let control = [KeyboardModifier::Control];
    let app_keeps = |code, key, modifiers: &[KeyboardModifier]| {
        default_action_in(ShortcutModifier::Control, code, key, modifiers)
    };
    for (code, key) in [
        ("KeyA", "a"),
        ("KeyS", "s"),
        ("KeyP", "p"),
        ("KeyF", "f"),
        ("KeyZ", "z"),
        ("KeyY", "y"),
        ("KeyI", "i"),
    ] {
        assert_eq!(
            app_keeps(code, key, &control),
            Some(DefaultAction::Prevent),
            "{key}"
        );
    }
    assert_eq!(
        app_keeps("KeyD", "d", &[KeyboardModifier::Alt]),
        Some(DefaultAction::Prevent)
    );
    for key in ["F1", "F3", "F6", "F7", "F10"] {
        assert_eq!(
            app_keeps(key, key, &[]),
            Some(DefaultAction::Prevent),
            "{key}"
        );
    }
    for (code, key) in [
        ("KeyA", "a"),
        ("Space", " "),
        ("ArrowLeft", "ArrowLeft"),
        ("Backspace", "Backspace"),
        ("Tab", "Tab"),
        ("Escape", "Escape"),
    ] {
        assert_eq!(
            app_keeps(code, key, &[]),
            Some(DefaultAction::Prevent),
            "{key}"
        );
    }
}

#[test]
fn a_key_that_makes_no_input_lavashell_can_read_keeps_its_browser_action() {
    let browser_runs = |code, key| {
        default_action_in(
            ShortcutModifier::Control,
            code,
            key,
            &[KeyboardModifier::Shift],
        )
    };
    assert_eq!(browser_runs("ShiftLeft", "Shift"), Some(DefaultAction::Run));
    assert_eq!(
        browser_runs("AudioVolumeUp", "AudioVolumeUp"),
        Some(DefaultAction::Run)
    );
}

#[test]
fn a_held_modifier_beyond_the_shortcut_modifier_leaves_the_key_without_input_lavashell_reads() {
    let typed = |shortcut, code, key, modifiers: &[KeyboardModifier]| {
        (input(code, key, modifiers).translate(shortcut))
            .map(|key| (key.types_text(), key.default_action(), key.stroke))
    };
    let unread = Some((false, DefaultAction::Run, stroke(None, None)));
    for (code, key) in [("KeyA", "a"), ("Tab", "Tab"), ("Enter", "Enter")] {
        assert_eq!(
            typed(
                ShortcutModifier::Meta,
                code,
                key,
                &[KeyboardModifier::Control]
            ),
            unread,
            "control {key}"
        );
    }
    for (code, key) in [("KeyA", "a"), ("ArrowLeft", "ArrowLeft")] {
        assert_eq!(
            typed(
                ShortcutModifier::Control,
                code,
                key,
                &[KeyboardModifier::Meta]
            ),
            unread,
            "meta {key}"
        );
    }
    let alt_graph = [
        KeyboardModifier::Control,
        KeyboardModifier::Alt,
        KeyboardModifier::AltGraph,
    ];
    assert_eq!(
        typed(ShortcutModifier::Control, "KeyA", "a", &alt_graph),
        Some((
            true,
            DefaultAction::Prevent,
            stroke(Some(Key::Character('a')), Some("a"))
        ))
    );
}

#[test]
fn where_meta_makes_shortcuts_keys_pressed_with_meta_lose_their_keyup_until_meta_is_released() {
    let keyup = |shortcut, code, key, modifiers: &[KeyboardModifier]| {
        (input(code, key, modifiers).translate(shortcut)).map(|key| key.keyup)
    };
    let meta = [KeyboardModifier::Meta];
    assert_eq!(
        keyup(ShortcutModifier::Meta, "KeyC", "c", &meta),
        Some(Keyup::LostWhileMetaHeld)
    );
    assert_eq!(
        keyup(ShortcutModifier::Meta, "MetaLeft", "Meta", &[]),
        Some(Keyup::EndsLostKeyups)
    );
    assert_eq!(
        keyup(ShortcutModifier::Meta, "MetaRight", "Meta", &[]),
        Some(Keyup::EndsLostKeyups)
    );
    assert_eq!(
        keyup(ShortcutModifier::Meta, "MetaLeft", "Meta", &meta),
        Some(Keyup::Reported)
    );
    assert_eq!(
        keyup(ShortcutModifier::Meta, "ShiftLeft", "Shift", &meta),
        Some(Keyup::Reported)
    );
    assert_eq!(
        keyup(ShortcutModifier::Meta, "KeyC", "c", &[]),
        Some(Keyup::Reported)
    );
    assert_eq!(
        keyup(ShortcutModifier::Control, "KeyC", "c", &meta),
        Some(Keyup::Reported)
    );
    assert_eq!(
        keyup(ShortcutModifier::Control, "MetaLeft", "Meta", &meta),
        Some(Keyup::Reported)
    );
}

#[test]
fn a_key_belongs_to_a_composition_while_composing_or_processed_by_an_input_method() {
    let mut composing = input("KeyA", "a", &[]);
    composing.composing = true;
    assert!(composing.belongs_to_composition());
    assert!(input("KeyA", "Process", &[]).belongs_to_composition());
    assert!(!input("KeyA", "a", &[]).belongs_to_composition());
}

#[test]
fn meta_shortcut_platforms_take_meta_and_other_platforms_take_control() {
    let meta = [
        "macOS",
        "iOS",
        "MacIntel",
        "Macintosh",
        "iPhone",
        "iPad",
        "iPod touch",
    ];
    let control = [
        "Win32",
        "Linux x86_64",
        "FreeBSD",
        "OpenBSD",
        "",
        "macintel",
    ];
    for platform in meta {
        assert_eq!(
            ShortcutModifier::for_platform(platform),
            ShortcutModifier::Meta,
            "{platform}"
        );
    }
    for platform in control {
        assert_eq!(
            ShortcutModifier::for_platform(platform),
            ShortcutModifier::Control,
            "{platform}"
        );
    }
}
