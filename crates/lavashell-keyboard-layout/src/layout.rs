// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::LanguageIdentifier;
use icu_locale_core::subtags::{Language, Region};

use crate::{Key, Output, Page, Slot, Typed};

pub type Rows = &'static [&'static [Slot]];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Off,
    Automatic,
    Manual,
    Locked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Letters {
    pub off: Rows,
    pub automatic: Rows,
    pub manual: Rows,
    pub locked: Rows,
}

impl Letters {
    #[must_use]
    pub fn rows(&self, shift: Shift) -> Rows {
        match shift {
            Shift::Off => self.off,
            Shift::Automatic => self.automatic,
            Shift::Manual => self.manual,
            Shift::Locked => self.locked,
        }
    }
}

#[derive(Debug)]
pub struct Layout {
    pub id: &'static str,
    pub language: Language,
    pub region: Option<Region>,
    pub name: &'static str,
    pub arrangement: &'static str,
    pub letters: Letters,
    pub symbols: Rows,
    pub more_symbols: Rows,
}

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Layout {}

impl Layout {
    #[must_use]
    pub fn written_in(&self, locale: &LanguageIdentifier) -> bool {
        locale.language == self.language
    }

    #[must_use]
    pub fn made_for_region_of(&self, locale: &LanguageIdentifier) -> bool {
        self.region.is_some() && self.region == locale.region
    }

    #[must_use]
    pub fn rows(&self, page: Page, shift: Shift) -> Rows {
        match page {
            Page::Letters => self.letters.rows(shift),
            Page::Symbols => self.symbols,
            Page::MoreSymbols => self.more_symbols,
        }
    }

    pub fn typed_letters(&self, shift: Shift) -> impl Iterator<Item = Typed> {
        (self.letters.rows(shift).iter().copied().flatten()).filter_map(|slot| match slot.key {
            Some(Key::Typed(typed)) => Some(typed),
            _ => None,
        })
    }

    #[must_use]
    pub fn has_key(&self, text: &str, shift: Shift) -> bool {
        self.typed_letters(shift)
            .any(|typed| typed.output.text == text)
    }

    #[must_use]
    pub fn variants_of(&self, text: &str, shift: Shift) -> &'static [Output] {
        (self.typed_letters(shift))
            .find(|typed| typed.output.text == text)
            .map_or(&[], |typed| typed.variants)
    }
}
