// SPDX-License-Identifier: GPL-3.0-only
// https://www.w3.org/TR/css-fonts-4/#generic-font-families
use lavashell_enum_values::enum_with_values;
use std::str::FromStr;
use std::{error, fmt};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum GenericFamily {
        Serif,
        SansSerif,
        Monospace,
        Cursive,
        Fantasy,
        SystemUi,
        UiSerif,
        UiSansSerif,
        UiMonospace,
        UiRounded,
        Emoji,
        Math,
        FangSong,
    }

    const ALL;
}

#[derive(Debug, PartialEq, Eq)]
pub struct UnknownGenericFamily;

impl GenericFamily {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Serif => "serif",
            Self::SansSerif => "sans-serif",
            Self::Monospace => "monospace",
            Self::Cursive => "cursive",
            Self::Fantasy => "fantasy",
            Self::SystemUi => "system-ui",
            Self::UiSerif => "ui-serif",
            Self::UiSansSerif => "ui-sans-serif",
            Self::UiMonospace => "ui-monospace",
            Self::UiRounded => "ui-rounded",
            Self::Emoji => "emoji",
            Self::Math => "math",
            Self::FangSong => "fangsong",
        }
    }
}

impl FromStr for GenericFamily {
    type Err = UnknownGenericFamily;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        (Self::ALL.into_iter())
            .find(|family| family.name() == name)
            .ok_or(UnknownGenericFamily)
    }
}

impl fmt::Display for UnknownGenericFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the name is not a generic font family")
    }
}

impl error::Error for UnknownGenericFamily {}
