// SPDX-License-Identifier: GPL-3.0-only
use std::str::FromStr;

use lavashell_keyboard_layout::{Key, Page};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum UnknownName {
    #[error("<{0}> is not an element of a keyboard")]
    Element(String),
    #[error("the keyboard cannot evaluate the condition {0}")]
    Condition(String),
    #[error("the key code {0} does not match a key of the keyboard")]
    Code(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutSetElement {
    Alphabet,
    AlphabetAutomaticShifted,
    AlphabetManualShifted,
    AlphabetShiftLocked,
    Symbols,
    SymbolsShifted,
}

impl LayoutSetElement {
    pub fn name(self) -> &'static str {
        match self {
            Self::Alphabet => "alphabet",
            Self::AlphabetAutomaticShifted => "alphabetAutomaticShifted",
            Self::AlphabetManualShifted => "alphabetManualShifted",
            Self::AlphabetShiftLocked => "alphabetShiftLocked",
            Self::Symbols => "symbols",
            Self::SymbolsShifted => "symbolsShifted",
        }
    }

    pub fn page(self) -> Page {
        match self {
            Self::Alphabet
            | Self::AlphabetAutomaticShifted
            | Self::AlphabetManualShifted
            | Self::AlphabetShiftLocked => Page::Letters,
            Self::Symbols => Page::Symbols,
            Self::SymbolsShifted => Page::MoreSymbols,
        }
    }

    pub fn replacement_when_missing(self) -> Option<Self> {
        self.upcases().then_some(Self::Alphabet)
    }

    pub fn upcases(self) -> bool {
        matches!(
            self,
            Self::AlphabetAutomaticShifted
                | Self::AlphabetManualShifted
                | Self::AlphabetShiftLocked
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Keyboard,
    Merge,
    Include,
    Row,
    Key,
    Spacer,
    Switch,
    Case,
    Default,
    KeyStyle,
}

impl FromStr for Tag {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, UnknownName> {
        Ok(match name {
            "Keyboard" => Self::Keyboard,
            "merge" => Self::Merge,
            "include" => Self::Include,
            "Row" => Self::Row,
            "Key" => Self::Key,
            "Spacer" => Self::Spacer,
            "switch" => Self::Switch,
            "case" => Self::Case,
            "default" => Self::Default,
            "key-style" => Self::KeyStyle,
            other => return Err(UnknownName::Element(other.to_owned())),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attribute {
    KeyboardLayout,
    KeyXPos,
    KeyWidth,
    KeyStyle,
    KeySpec,
    KeyHintLabel,
    KeyLabelFlags,
    MoreKeys,
    AdditionalMoreKeys,
    StyleName,
    ParentStyle,
}

impl Attribute {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "keyboardLayout" => Self::KeyboardLayout,
            "keyXPos" => Self::KeyXPos,
            "keyWidth" => Self::KeyWidth,
            "keyStyle" => Self::KeyStyle,
            "keySpec" => Self::KeySpec,
            "keyHintLabel" => Self::KeyHintLabel,
            "keyLabelFlags" => Self::KeyLabelFlags,
            "moreKeys" => Self::MoreKeys,
            "additionalMoreKeys" => Self::AdditionalMoreKeys,
            "styleName" => Self::StyleName,
            "parentStyle" => Self::ParentStyle,
            _ => return None,
        })
    }
}

pub const PRESERVE_CASE: &str = "preserveCase";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    KeyboardLayoutSetElement,
    KeyboardLayoutSet,
    Mode,
    ImeAction,
    KeyboardTheme,
    IsIconDefined,
    LanguageCode,
    CountryCode,
    LocaleCode,
    PasswordInput,
    NavigateNext,
    NavigatePrevious,
    IsMultiLine,
    HasShortcutKey,
    IsSplitLayout,
    ClobberSettingsKey,
    LanguageSwitchKeyEnabled,
}

impl FromStr for Condition {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, UnknownName> {
        Ok(match name {
            "keyboardLayoutSetElement" => Self::KeyboardLayoutSetElement,
            "keyboardLayoutSet" => Self::KeyboardLayoutSet,
            "mode" => Self::Mode,
            "imeAction" => Self::ImeAction,
            "keyboardTheme" => Self::KeyboardTheme,
            "isIconDefined" => Self::IsIconDefined,
            "languageCode" => Self::LanguageCode,
            "countryCode" => Self::CountryCode,
            "localeCode" => Self::LocaleCode,
            "passwordInput" => Self::PasswordInput,
            "navigateNext" => Self::NavigateNext,
            "navigatePrevious" => Self::NavigatePrevious,
            "isMultiLine" => Self::IsMultiLine,
            "hasShortcutKey" => Self::HasShortcutKey,
            "isSplitLayout" => Self::IsSplitLayout,
            "clobberSettingsKey" => Self::ClobberSettingsKey,
            "languageSwitchKeyEnabled" => Self::LanguageSwitchKeyEnabled,
            other => return Err(UnknownName::Condition(other.to_owned())),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Shift,
    SwitchAlphaSymbol,
    Delete,
    Space,
    Enter,
    LanguageSwitch,
}

impl FromStr for Code {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, UnknownName> {
        Ok(match name {
            "key_shift" => Self::Shift,
            "key_switch_alpha_symbol" => Self::SwitchAlphaSymbol,
            "key_delete" => Self::Delete,
            "key_space" => Self::Space,
            "key_enter" => Self::Enter,
            "key_language_switch" => Self::LanguageSwitch,
            other => return Err(UnknownName::Code(other.to_owned())),
        })
    }
}

impl Code {
    pub fn key_on(self, page: Page) -> Key {
        match (self, page) {
            (Self::Shift, Page::Letters) => Key::Shift,
            (Self::Shift, Page::Symbols) => Key::Page(Page::MoreSymbols),
            (Self::Shift, Page::MoreSymbols) | (Self::SwitchAlphaSymbol, Page::Letters) => {
                Key::Page(Page::Symbols)
            }
            (Self::SwitchAlphaSymbol, Page::Symbols | Page::MoreSymbols) => {
                Key::Page(Page::Letters)
            }
            (Self::Delete, _) => Key::Delete,
            (Self::Space, _) => Key::Space,
            (Self::Enter, _) => Key::Action,
            (Self::LanguageSwitch, _) => Key::Globe,
        }
    }
}

#[cfg(test)]
mod tests;
