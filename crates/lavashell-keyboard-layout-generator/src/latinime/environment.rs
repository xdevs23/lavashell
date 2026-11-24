// SPDX-License-Identifier: GPL-3.0-only
use std::str::ParseBoolError;

use thiserror::Error;

use super::spec::{GrammarError, listed_names};
use super::subtypes::Subtype;
use super::vocabulary::{Condition, LayoutSetElement};

#[derive(Debug, Error)]
pub enum ConditionError {
    #[error("the condition value {value} is neither true nor false")]
    NotBoolean {
        value: String,
        source: ParseBoolError,
    },
    #[error(transparent)]
    Grammar(#[from] GrammarError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evaluation {
    Holds,
    Fails,
}

impl From<bool> for Evaluation {
    fn from(holds: bool) -> Self {
        if holds { Self::Holds } else { Self::Fails }
    }
}

pub struct Environment<'a> {
    element: LayoutSetElement,
    subtype: &'a Subtype,
    mode: &'static str,
    ime_action: &'static str,
    theme: &'static str,
    icons_defined: bool,
    true_flags: &'static [Condition],
}

impl<'a> Environment<'a> {
    pub fn new(element: LayoutSetElement, subtype: &'a Subtype) -> Self {
        Self {
            element,
            subtype,
            mode: "text",
            ime_action: "actionUnspecified",
            theme: "LXXLight",
            icons_defined: false,
            true_flags: &[
                Condition::ClobberSettingsKey,
                Condition::LanguageSwitchKeyEnabled,
            ],
        }
    }

    pub fn evaluate(
        &self,
        condition: Condition,
        value: &str,
    ) -> Result<Evaluation, ConditionError> {
        let listed = |answer: &str| -> Result<Evaluation, ConditionError> {
            Ok(listed_names(value)?.contains(&answer).into())
        };
        let boolean = |answer: bool| {
            (value.parse::<bool>())
                .map(|asked| Evaluation::from(asked == answer))
                .map_err(|source| ConditionError::NotBoolean {
                    value: value.to_owned(),
                    source,
                })
        };
        let locale = &self.subtype.locale;
        match condition {
            Condition::KeyboardLayoutSetElement => listed(self.element.name()),
            Condition::KeyboardLayoutSet => listed(&self.subtype.layout_set),
            Condition::Mode => listed(self.mode),
            Condition::ImeAction => listed(self.ime_action),
            Condition::KeyboardTheme => listed(self.theme),
            Condition::IsIconDefined => Ok(self.icons_defined.into()),
            Condition::LanguageCode => listed(locale.language.as_str()),
            Condition::CountryCode => match locale.region {
                Some(region) => listed(region.as_str()),
                None => Ok(Evaluation::Fails),
            },
            Condition::LocaleCode => listed(&self.subtype.locale_code),
            Condition::PasswordInput
            | Condition::NavigateNext
            | Condition::NavigatePrevious
            | Condition::IsMultiLine
            | Condition::HasShortcutKey
            | Condition::IsSplitLayout
            | Condition::ClobberSettingsKey
            | Condition::LanguageSwitchKeyEnabled => boolean(self.true_flags.contains(&condition)),
        }
    }
}
