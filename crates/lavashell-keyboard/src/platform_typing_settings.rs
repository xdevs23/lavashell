// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::LanguageIdentifier;
use lavashell_core::platform::{
    DOUBLE_PRESS, KEY_REPEAT, KEYBOARD_PREFERENCES, KeyRepeat, KeyboardPreferences, LOCALES,
    LONG_PRESS,
};
use lavashell_core::prelude::Ui;
use lavashell_keyboard_layout::canonical_locale;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlatformTypingSettings {
    pub long_press: Duration,
    pub double_press: Duration,
    pub key_repeat: Option<KeyRepeat>,
    pub preferences: KeyboardPreferences,
    pub locales: Vec<LanguageIdentifier>,
}

impl PlatformTypingSettings {
    pub fn read(ui: &Ui) -> Self {
        Self {
            long_press: ui.local(&LONG_PRESS),
            double_press: ui.local(&DOUBLE_PRESS),
            key_repeat: ui.local(&KEY_REPEAT),
            preferences: ui.local(&KEYBOARD_PREFERENCES),
            locales: ui
                .local(&LOCALES)
                .into_iter()
                .map(canonical_locale)
                .collect(),
        }
    }
}
