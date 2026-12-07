// SPDX-License-Identifier: GPL-3.0-only
use std::str::FromStr;

use lavashell_enum_values::enum_with_values;
use lavashell_keyboard_layout::{Key, Page};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum UnknownName {
    #[error("<{0}> is not an element of a keyboard")]
    Element(String),
    #[error("the keyboard cannot evaluate the condition {0}")]
    Condition(String),
    #[error("{0} is not an attribute of a keyboard element")]
    Attribute(String),
    #[error("{} is not an attribute of <{}>", .attribute.name(), .element.name())]
    AttributeOf { element: Tag, attribute: Attribute },
    #[error("{0} is not a label flag of a key")]
    LabelFlag(String),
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

enum_with_values! {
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

    const ALL;
}

impl Tag {
    pub fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "Keyboard",
            Self::Merge => "merge",
            Self::Include => "include",
            Self::Row => "Row",
            Self::Key => "Key",
            Self::Spacer => "Spacer",
            Self::Switch => "switch",
            Self::Case => "case",
            Self::Default => "default",
            Self::KeyStyle => "key-style",
        }
    }

    pub fn allows(self, attribute: Attribute) -> bool {
        use Attribute::{
            AdditionalMoreKeys, AltCode, BackgroundType, KeyActionFlags, KeyHintLabel,
            KeyHintLabelVerticalAdjustment, KeyIconDisabled, KeyLabelFlags, KeySpec, KeyStyle,
            KeyWidth, KeyXPos, KeyboardLayout, MoreKeys, ParentStyle, StyleName, VisualInsetsLeft,
            VisualInsetsRight,
        };
        match self {
            Self::Key => matches!(
                attribute,
                KeyXPos
                    | KeyWidth
                    | KeyStyle
                    | KeySpec
                    | KeyHintLabel
                    | KeyLabelFlags
                    | MoreKeys
                    | AdditionalMoreKeys
                    | AltCode
                    | BackgroundType
                    | KeyActionFlags
                    | KeyHintLabelVerticalAdjustment
                    | KeyIconDisabled
                    | VisualInsetsLeft
                    | VisualInsetsRight
            ),
            Self::KeyStyle => matches!(
                attribute,
                StyleName
                    | ParentStyle
                    | KeySpec
                    | KeyHintLabel
                    | KeyLabelFlags
                    | MoreKeys
                    | AdditionalMoreKeys
                    | AltCode
                    | BackgroundType
                    | KeyActionFlags
                    | KeyIconDisabled
            ),
            Self::Row => matches!(attribute, KeyWidth | KeyLabelFlags | BackgroundType),
            Self::Include => matches!(
                attribute,
                KeyboardLayout | KeyXPos | KeyWidth | KeyLabelFlags | BackgroundType
            ),
            Self::Spacer => matches!(attribute, KeyXPos | KeyWidth),
            Self::Keyboard | Self::Merge | Self::Switch | Self::Case | Self::Default => false,
        }
    }
}

impl FromStr for Tag {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, UnknownName> {
        (Self::ALL.into_iter())
            .find(|tag| tag.name() == name)
            .ok_or_else(|| UnknownName::Element(name.to_owned()))
    }
}

enum_with_values! {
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
        AltCode,
        BackgroundType,
        KeyActionFlags,
        KeyHintLabelVerticalAdjustment,
        KeyIconDisabled,
        VisualInsetsLeft,
        VisualInsetsRight,
    }

    const ALL;
}

impl Attribute {
    pub fn name(self) -> &'static str {
        match self {
            Self::KeyboardLayout => "keyboardLayout",
            Self::KeyXPos => "keyXPos",
            Self::KeyWidth => "keyWidth",
            Self::KeyStyle => "keyStyle",
            Self::KeySpec => "keySpec",
            Self::KeyHintLabel => "keyHintLabel",
            Self::KeyLabelFlags => "keyLabelFlags",
            Self::MoreKeys => "moreKeys",
            Self::AdditionalMoreKeys => "additionalMoreKeys",
            Self::StyleName => "styleName",
            Self::ParentStyle => "parentStyle",
            Self::AltCode => "altCode",
            Self::BackgroundType => "backgroundType",
            Self::KeyActionFlags => "keyActionFlags",
            Self::KeyHintLabelVerticalAdjustment => "keyHintLabelVerticalAdjustment",
            Self::KeyIconDisabled => "keyIconDisabled",
            Self::VisualInsetsLeft => "visualInsetsLeft",
            Self::VisualInsetsRight => "visualInsetsRight",
        }
    }

    pub fn of(element: Tag, name: &str) -> Result<Self, UnknownName> {
        let attribute = name.parse::<Self>()?;
        if element.allows(attribute) {
            Ok(attribute)
        } else {
            Err(UnknownName::AttributeOf { element, attribute })
        }
    }
}

impl FromStr for Attribute {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, UnknownName> {
        (Self::ALL.into_iter())
            .find(|attribute| attribute.name() == name)
            .ok_or_else(|| UnknownName::Attribute(name.to_owned()))
    }
}

const DISABLE_KEY_HINT_LABEL: &str = "disableKeyHintLabel";

const DISABLE_ADDITIONAL_MORE_KEYS: &str = "disableAdditionalMoreKeys";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum UnsupportedLabelFlag {
    #[error(
        "the label flag {DISABLE_KEY_HINT_LABEL} removes the hint of a key, which the generator does not support"
    )]
    DisableKeyHintLabel,
    #[error(
        "the label flag {DISABLE_ADDITIONAL_MORE_KEYS} removes the additional more keys of a key, which the generator does not support"
    )]
    DisableAdditionalMoreKeys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelFlag {
    PreserveCase,
    Unsupported(UnsupportedLabelFlag),
    DecidedByKeyboard,
}

impl FromStr for LabelFlag {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, UnknownName> {
        Ok(match name {
            "preserveCase" => Self::PreserveCase,
            DISABLE_KEY_HINT_LABEL => Self::Unsupported(UnsupportedLabelFlag::DisableKeyHintLabel),
            DISABLE_ADDITIONAL_MORE_KEYS => {
                Self::Unsupported(UnsupportedLabelFlag::DisableAdditionalMoreKeys)
            }
            "alignHintLabelToBottom"
            | "alignIconToBottom"
            | "alignLabelOffCenter"
            | "fontNormal"
            | "fontMonoSpace"
            | "fontDefault"
            | "followKeyLargeLetterRatio"
            | "followKeyLetterRatio"
            | "followKeyLabelRatio"
            | "followKeyHintLabelRatio"
            | "hasPopupHint"
            | "hasShiftedLetterHint"
            | "hasHintLabel"
            | "autoXScale"
            | "autoScale"
            | "shiftedLetterActivated"
            | "fromCustomActionLabel"
            | "followFunctionalTextColor"
            | "keepBackgroundAspectRatio" => Self::DecidedByKeyboard,
            other => return Err(UnknownName::LabelFlag(other.to_owned())),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyCasing {
    #[default]
    FollowsShift,
    Preserved,
}

impl KeyCasing {
    pub fn combined_with(self, other: Self) -> Self {
        match (self, other) {
            (Self::FollowsShift, Self::FollowsShift) => Self::FollowsShift,
            (Self::Preserved, _) | (_, Self::Preserved) => Self::Preserved,
        }
    }
}

impl LabelFlag {
    pub fn casing(self) -> Result<KeyCasing, UnsupportedLabelFlag> {
        match self {
            Self::PreserveCase => Ok(KeyCasing::Preserved),
            Self::DecidedByKeyboard => Ok(KeyCasing::FollowsShift),
            Self::Unsupported(unsupported) => Err(unsupported),
        }
    }
}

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
