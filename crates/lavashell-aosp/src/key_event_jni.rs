// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::host_jni::{bool_of, int_of, static_int_of};
use jni::objects::JObject;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{KeyInput, KeyPhase};
use lavashell_core::keyboard::{Key, KeyStroke};
use lavashell_core::ui::InputModifiers;
use ndk::event::{KeyAction, Keycode, MetaState};
use std::num::TryFromIntError;

const KEY_EVENT: &JNIStr = jni_str!("android/view/KeyEvent");
const KEY_CHARACTER_MAP: &JNIStr = jni_str!("android/view/KeyCharacterMap");

#[derive(Debug, thiserror::Error)]
pub enum KeyEventError {
    #[error("an exception is pending, so JNI cannot convert the KeyEvent")]
    PendingException,
    #[error("the KeyEvent to convert is null")]
    NullKeyEvent,
    #[error("cannot check whether the object to convert is a KeyEvent")]
    KeyEventClass(#[source] jni::errors::Error),
    #[error("the object to convert is not a KeyEvent")]
    NotAKeyEvent,
    #[error("cannot read the KeyEvent")]
    ReadKeyEvent(#[source] jni::errors::Error),
    #[error("cannot read the meta state masks of a KeyEvent or the combining accent flag")]
    ReadKeyConstants(#[source] jni::errors::Error),
    #[error("the KeyEvent has the negative scan code {scan_code}")]
    NegativeScanCode {
        scan_code: jint,
        #[source]
        negative: TryFromIntError,
    },
    #[error("the KeyEvent has the negative meta state {meta:#x}")]
    NegativeMetaState {
        meta: jint,
        #[source]
        negative: TryFromIntError,
    },
}

pub fn key_input_of(
    env: &mut Env<'_>,
    event: &JObject<'_>,
) -> Result<Option<KeyInput>, KeyEventError> {
    ensure_key_event(env, event)?;
    let phase = match KeyAction::from(read_int(env, event, jni_str!("getAction"))?) {
        KeyAction::Down if read_int(env, event, jni_str!("getRepeatCount"))? > 0 => {
            KeyPhase::Repeated
        }
        KeyAction::Down => KeyPhase::Pressed,
        KeyAction::Up => KeyPhase::Released,
        _ => return Ok(None),
    };
    let named = named_key(Keycode::from(read_int(env, event, jni_str!("getKeyCode"))?));
    let system = bool_of(env, event, jni_str!("isSystem")).map_err(KeyEventError::ReadKeyEvent)?;
    if named.is_none() && system {
        return Ok(None);
    }
    let scan_code = read_int(env, event, jni_str!("getScanCode"))?;
    let scan_code =
        u32::try_from(scan_code).map_err(|negative| KeyEventError::NegativeScanCode {
            scan_code,
            negative,
        })?;
    let meta = read_int(env, event, jni_str!("getMetaState"))?;
    let meta_state = MetaState(
        u32::try_from(meta)
            .map_err(|negative| KeyEventError::NegativeMetaState { meta, negative })?,
    );
    let constants = KeyConstants::read(env).map_err(KeyEventError::ReadKeyConstants)?;
    let typed = constants.character(read_int(env, event, jni_str!("getUnicodeChar"))?);
    let unmodified = unicode_char_with(env, event, meta & !constants.shortcut_modifiers)
        .map_err(KeyEventError::ReadKeyEvent)?;
    Ok(Some(KeyInput {
        scan_code,
        stroke: KeyStroke {
            key: named.or_else(|| constants.character(unmodified).map(Key::Character)),
            text: typed.map(String::from),
        },
        phase,
        modifiers: InputModifiers {
            control: meta_state.ctrl_on(),
            shift: meta_state.shift_on(),
            alt: meta_state.alt_on() && typed.is_none(),
        },
    }))
}

fn ensure_key_event(env: &mut Env<'_>, event: &JObject<'_>) -> Result<(), KeyEventError> {
    if env.exception_check() {
        return Err(KeyEventError::PendingException);
    }
    if event.as_raw().is_null() {
        return Err(KeyEventError::NullKeyEvent);
    }
    if env
        .is_instance_of(event, KEY_EVENT)
        .map_err(KeyEventError::KeyEventClass)?
    {
        Ok(())
    } else {
        Err(KeyEventError::NotAKeyEvent)
    }
}

fn read_int(
    env: &mut Env<'_>,
    event: &JObject<'_>,
    method: &JNIStr,
) -> Result<jint, KeyEventError> {
    int_of(env, event, method).map_err(KeyEventError::ReadKeyEvent)
}

struct KeyConstants {
    shortcut_modifiers: jint,
    combining_accent: jint,
}

impl KeyConstants {
    fn read(env: &mut Env<'_>) -> jni::errors::Result<Self> {
        let shortcut_modifiers = static_int_of(env, KEY_EVENT, jni_str!("META_CTRL_MASK"))?
            | static_int_of(env, KEY_EVENT, jni_str!("META_ALT_MASK"))?
            | static_int_of(env, KEY_EVENT, jni_str!("META_META_MASK"))?;
        let combining_accent = static_int_of(env, KEY_CHARACTER_MAP, jni_str!("COMBINING_ACCENT"))?;
        Ok(Self {
            shortcut_modifiers,
            combining_accent,
        })
    }

    fn character(&self, unicode: jint) -> Option<char> {
        if unicode & self.combining_accent != 0 {
            return None;
        }
        (u32::try_from(unicode).ok())
            .filter(|&code| code != 0)
            .and_then(char::from_u32)
    }
}

fn unicode_char_with(
    env: &mut Env<'_>,
    event: &JObject<'_>,
    meta: jint,
) -> jni::errors::Result<jint> {
    env.call_method(
        event,
        jni_str!("getUnicodeChar"),
        jni_sig!("(I)I"),
        &[JValue::Int(meta)],
    )
    .and_then(JValueOwned::i)
}

fn named_key(code: Keycode) -> Option<Key> {
    Some(match code {
        Keycode::Tab => Key::Tab,
        Keycode::Enter | Keycode::NumpadEnter | Keycode::DpadCenter => Key::Enter,
        Keycode::Del => Key::Backspace,
        Keycode::ForwardDel => Key::Delete,
        Keycode::Insert => Key::Insert,
        Keycode::Space => Key::Space,
        Keycode::Escape => Key::Escape,
        Keycode::Menu => Key::Menu,
        Keycode::DpadUp => Key::Up,
        Keycode::DpadDown => Key::Down,
        Keycode::DpadLeft => Key::Left,
        Keycode::DpadRight => Key::Right,
        Keycode::PageUp => Key::PageUp,
        Keycode::PageDown => Key::PageDown,
        Keycode::MoveHome => Key::Home,
        Keycode::MoveEnd => Key::End,
        Keycode::F1 => Key::F1,
        Keycode::F2 => Key::F2,
        Keycode::F3 => Key::F3,
        Keycode::F4 => Key::F4,
        Keycode::F5 => Key::F5,
        Keycode::F6 => Key::F6,
        Keycode::F7 => Key::F7,
        Keycode::F8 => Key::F8,
        Keycode::F9 => Key::F9,
        Keycode::F10 => Key::F10,
        Keycode::F11 => Key::F11,
        Keycode::F12 => Key::F12,
        _ => return None,
    })
}
