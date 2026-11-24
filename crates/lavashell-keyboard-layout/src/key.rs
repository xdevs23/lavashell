// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::enum_with_values;

use crate::Percent;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Page {
        Letters,
        Symbols,
        MoreSymbols,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    pub label: &'static str,
    pub text: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typed {
    pub output: Output,
    pub hint: Option<&'static str>,
    pub more: &'static [Output],
    pub variants: &'static [Output],
}

impl Typed {
    #[must_use]
    pub fn of(output: Output) -> Self {
        Self {
            output,
            hint: None,
            more: &[],
            variants: &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Typed(Typed),
    Shift,
    Delete,
    Page(Page),
    Globe,
    Hide,
    Space,
    Action,
}

impl Key {
    #[must_use]
    pub fn acts_on_press(self) -> bool {
        matches!(self, Self::Delete)
    }

    #[must_use]
    pub fn typed_text(self) -> Option<&'static str> {
        match self {
            Self::Typed(typed) => Some(typed.output.text),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub key: Option<Key>,
    pub span: Percent,
}
