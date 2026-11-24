// SPDX-License-Identifier: GPL-3.0-only
use std::fmt;
use std::iter::once;

use icu_locale_core::LanguageIdentifier;
use icu_locale_core::subtags::{Language, Region, language};
use lavashell_keyboard_layout::{Key, Layout, Letters, Percent, Rows, Slot, canonical_locale};
use thiserror::Error;

use crate::casing::titlecased;
use crate::languages::{LanguageError, native_name, writes_right_to_left};
use crate::latinime::{LatinIme, ReadError, Subtype, SubtypeKeyboard};

const NO_LANGUAGE: Language = language!("zz");

const HIDE_KEY: Percent = Percent::from_percent(10);

#[derive(Debug, Error)]
pub enum ShippingError {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error("cannot name the layout {id}")]
    Name { id: LayoutId, source: LanguageError },
    #[error("two subtypes of LatinIME give the layout {0} different keys")]
    DifferentDuplicates(LayoutId),
    #[error("the space bar of the layout {0} is too narrow to make room for the hide key")]
    NarrowSpace(LayoutId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutId {
    language: Language,
    region: Option<Region>,
    layout_set: String,
}

impl fmt::Display for LayoutId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.region {
            Some(region) => write!(formatter, "{}-{region}-{}", self.language, self.layout_set),
            None => write!(formatter, "{}-{}", self.language, self.layout_set),
        }
    }
}

pub fn shipped_layouts(latinime: &LatinIme<'_>) -> Result<Vec<Layout>, ShippingError> {
    let mut layouts: Vec<Layout> = Vec::new();
    for subtype in latinime.subtypes() {
        let locale = canonical_locale(subtype.locale.clone());
        if subtype.locale.language == NO_LANGUAGE || writes_right_to_left(&locale) {
            continue;
        }
        let keyboard = latinime.keyboard(subtype)?;
        let id = LayoutId {
            language: locale.language,
            region: region_changing_keys(latinime, subtype, &keyboard)?,
            layout_set: subtype.layout_set.clone(),
        };
        let layout = shipped_layout(latinime, subtype, &keyboard, &id)?;
        match layouts.iter().find(|shipped| shipped.id == layout.id) {
            None => layouts.push(layout),
            Some(shipped) if has_same_keys(shipped, &layout) => {}
            Some(_) => return Err(ShippingError::DifferentDuplicates(id)),
        }
    }
    Ok(layouts)
}

fn region_changing_keys(
    latinime: &LatinIme<'_>,
    subtype: &Subtype,
    keyboard: &SubtypeKeyboard,
) -> Result<Option<Region>, ReadError> {
    let Some(language_only) = subtype.without_region() else {
        return Ok(None);
    };
    let changes_keys = latinime.keyboard(&language_only)? != *keyboard;
    Ok(subtype.locale.region.filter(|_| changes_keys))
}

fn shipped_layout(
    latinime: &LatinIme<'_>,
    subtype: &Subtype,
    keyboard: &SubtypeKeyboard,
    id: &LayoutId,
) -> Result<Layout, ShippingError> {
    let name = match &subtype.root_locale_name {
        Some(name) => name.clone(),
        None => native_name(id.language).map_err(|source| ShippingError::Name {
            id: id.clone(),
            source,
        })?,
    };
    let arrangement = match latinime.predefined_name(&id.layout_set) {
        Some(name) => name.to_owned(),
        None => (id.layout_set.split('_'))
            .map(|word| titlecased(word, &LanguageIdentifier::UNKNOWN))
            .collect::<Vec<_>>()
            .join(" "),
    };
    let rows = |rows: Rows| with_hide_key(rows, id);
    let letters = keyboard.letters;
    Ok(Layout {
        id: id.to_string().leak(),
        language: id.language,
        region: id.region,
        name: name.leak(),
        arrangement: arrangement.leak(),
        letters: Letters {
            off: rows(letters.off)?,
            automatic: rows(letters.automatic)?,
            manual: rows(letters.manual)?,
            locked: rows(letters.locked)?,
        },
        symbols: rows(keyboard.symbols)?,
        more_symbols: rows(keyboard.more_symbols)?,
    })
}

fn has_same_keys(first: &Layout, second: &Layout) -> bool {
    (
        first.name,
        first.arrangement,
        first.letters,
        first.symbols,
        first.more_symbols,
    ) == (
        second.name,
        second.arrangement,
        second.letters,
        second.symbols,
        second.more_symbols,
    )
}

fn with_hide_key(rows: Rows, id: &LayoutId) -> Result<Rows, ShippingError> {
    let row_with_hide_key = |row: &'static [Slot]| -> Result<&'static [Slot], ShippingError> {
        if !row.iter().any(|slot| slot.key == Some(Key::Space)) {
            return Ok(row);
        }
        let hide = Slot {
            key: Some(Key::Hide),
            span: HIDE_KEY,
        };
        let slots = once(Ok(hide))
            .chain(row.iter().map(|slot| match slot.key {
                Some(Key::Space) if slot.span > HIDE_KEY => Ok(Slot {
                    span: slot.span - HIDE_KEY,
                    ..*slot
                }),
                Some(Key::Space) => Err(ShippingError::NarrowSpace(id.clone())),
                _ => Ok(*slot),
            }))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(slots.leak())
    };
    let rows = (rows.iter().copied())
        .map(row_with_hide_key)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.leak())
}

#[cfg(test)]
mod tests;
