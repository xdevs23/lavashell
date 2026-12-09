// SPDX-License-Identifier: GPL-3.0-only
use crate::default_action::DefaultAction;
use browser_shortcuts::BROWSER_SHORTCUTS;
use lavashell_core::keyboard::{Key, KeyStroke, Shortcut};
use lavashell_core::ui::InputModifiers;
use lavashell_core::view::InputEvent;
use lavashell_enum_values::flag_set;

mod browser_shortcuts;
mod physical;

pub(crate) use physical::linux_key_code;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardInput {
    pub code: String,
    pub key: String,
    pub modifiers: KeyboardModifiers,
    pub phase: KeyPhase,
    pub composing: bool,
}

flag_set!(
    pub enum KeyboardModifier in KeyboardModifiers {
        Shift => shift,
        Control => control,
        Alt => alt,
        Meta => meta,
        AltGraph => alt_graph,
    }
    pub const ALL;
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    Pressed,
    Repeated,
    Released,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutModifier {
    Control,
    Meta,
}

// https://wicg.github.io/ua-client-hints/#sec-ch-ua-platform
// https://html.spec.whatwg.org/multipage/system-state.html#dom-navigator-platform
const PLATFORMS_TAKING_META_SHORTCUTS: [&str; 6] =
    ["macOS", "iOS", "Mac", "iPhone", "iPad", "iPod"];

impl ShortcutModifier {
    #[must_use]
    pub fn for_platform(platform: &str) -> Self {
        if (PLATFORMS_TAKING_META_SHORTCUTS.iter()).any(|prefix| platform.starts_with(prefix)) {
            Self::Meta
        } else {
            Self::Control
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keyup {
    Reported,
    LostWhileMetaHeld,
    EndsLostKeyups,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TranslatedKey {
    pub(crate) code: u32,
    pub(crate) stroke: KeyStroke,
    pub(crate) modifiers: InputModifiers,
    pub(crate) keyup: Keyup,
}

impl TranslatedKey {
    pub(crate) fn types_text(&self) -> bool {
        let InputModifiers { control, alt, .. } = self.modifiers;
        self.stroke.text.is_some() && !control && !alt
    }

    pub(crate) fn default_action(&self) -> DefaultAction {
        let reserved_by_browser =
            match InputEvent::from_key_press(self.stroke.clone(), self.modifiers) {
                Some(InputEvent::Shortcut(shortcut)) => BROWSER_SHORTCUTS.contains(&shortcut),
                Some(InputEvent::Key { key, shift }) => BROWSER_SHORTCUTS.contains(&Shortcut {
                    shift,
                    ..Shortcut::key(key)
                }),
                Some(_) => false,
                None => true,
            };
        if reserved_by_browser {
            DefaultAction::Run
        } else {
            DefaultAction::Prevent
        }
    }
}

impl KeyboardInput {
    pub(crate) fn belongs_to_composition(&self) -> bool {
        const PROCESSED_BY_INPUT_METHOD: &str = "Process";
        self.composing || self.key == PROCESSED_BY_INPUT_METHOD
    }

    pub(crate) fn translate(&self, shortcut: ShortcutModifier) -> Option<TranslatedKey> {
        let code = linux_key_code(&self.code)?;
        let mut stroke = key_stroke(&self.key);
        let modifiers = self
            .modifiers
            .input_modifiers(shortcut, stroke.text.is_some());
        if self.modifiers.holds_unreported_modifier(shortcut) {
            stroke = KeyStroke {
                key: None,
                text: None,
            };
        }
        Some(TranslatedKey {
            code,
            stroke,
            modifiers,
            keyup: self.keyup(shortcut),
        })
    }

    fn keyup(&self, shortcut: ShortcutModifier) -> Keyup {
        match (shortcut, modifier_key(&self.code)) {
            (ShortcutModifier::Meta, Some(KeyboardModifier::Meta)) if !self.modifiers.meta() => {
                Keyup::EndsLostKeyups
            }
            (ShortcutModifier::Meta, None) if self.modifiers.meta() => Keyup::LostWhileMetaHeld,
            (ShortcutModifier::Meta | ShortcutModifier::Control, _) => Keyup::Reported,
        }
    }
}

impl KeyboardModifiers {
    fn input_modifiers(self, shortcut: ShortcutModifier, types_text: bool) -> InputModifiers {
        let typing_level = self.alt_graph();
        let (shortcut_held, alt_held) = match shortcut {
            ShortcutModifier::Control => (self.control(), self.alt()),
            ShortcutModifier::Meta => (self.meta(), self.alt() && !types_text),
        };
        InputModifiers {
            control: shortcut_held && !typing_level,
            shift: self.shift(),
            alt: alt_held && !typing_level,
        }
    }

    fn holds_unreported_modifier(self, shortcut: ShortcutModifier) -> bool {
        let unreported = match shortcut {
            ShortcutModifier::Control => self.meta(),
            ShortcutModifier::Meta => self.control(),
        };
        unreported && !self.alt_graph()
    }
}

// https://www.w3.org/TR/2025/REC-uievents-code-20250422/#key-alphanumeric-functional
fn modifier_key(code: &str) -> Option<KeyboardModifier> {
    match code {
        "ShiftLeft" | "ShiftRight" => Some(KeyboardModifier::Shift),
        "ControlLeft" | "ControlRight" => Some(KeyboardModifier::Control),
        "AltLeft" | "AltRight" => Some(KeyboardModifier::Alt),
        "MetaLeft" | "MetaRight" => Some(KeyboardModifier::Meta),
        _ => None,
    }
}

// https://www.w3.org/TR/2025/REC-uievents-key-20250422/#key-attribute-value
fn key_stroke(value: &str) -> KeyStroke {
    if let Some(key) = named_key(value) {
        return KeyStroke {
            key: Some(key),
            text: None,
        };
    }
    if is_named_key_value(value) || value.is_empty() {
        return KeyStroke {
            key: None,
            text: None,
        };
    }
    let mut characters = value.chars();
    let key = match (characters.next(), characters.next()) {
        (Some(' '), None) => Some(Key::Space),
        (Some(character), None) => Some(Key::Character(character)),
        _ => None,
    };
    KeyStroke {
        key,
        text: Some(value.to_owned()),
    }
}

fn is_named_key_value(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_uppercase())
        && characters.clone().next().is_some()
        && characters.all(|character| character.is_ascii_alphanumeric())
}

// https://www.w3.org/TR/2025/REC-uievents-key-20250422/#named-key-attribute-values
fn named_key(value: &str) -> Option<Key> {
    Some(match value {
        "Tab" => Key::Tab,
        "Enter" => Key::Enter,
        "Backspace" => Key::Backspace,
        "Insert" => Key::Insert,
        "Delete" => Key::Delete,
        "Escape" => Key::Escape,
        "ContextMenu" => Key::Menu,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Home" => Key::Home,
        "End" => Key::End,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
