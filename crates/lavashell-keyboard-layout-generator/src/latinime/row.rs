// SPDX-License-Identifier: GPL-3.0-only
use std::cmp::Ordering;

use lavashell_keyboard_layout::{Key, Percent, Slot};
use thiserror::Error;

use super::spec::Width;
use super::vocabulary::KeyCasing;

const WRITTEN_WIDTH_ROUNDING: Percent = Percent::from_ten_thousandths(5);

#[derive(Debug, Error)]
pub enum RowError {
    #[error("a key does not have a width")]
    NoWidth,
    #[error("a key starting at {x:?} overlaps the keys before it, which end at {end:?}")]
    Overlap { x: Percent, end: Percent },
    #[error("a key at {x:?} has a width of zero or less")]
    NoRoom { x: Percent },
    #[error("the keys of a row end at {end:?}, past the right edge by more than their rounding")]
    TooWide { end: Percent },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeyDefaults {
    width: Width,
    casing: KeyCasing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IncludeDepth(usize);

pub struct Row {
    end: Percent,
    defaults: KeyDefaults,
    includes: Vec<KeyDefaults>,
    slots: Vec<Slot>,
}

impl Row {
    pub fn new(width: Option<Width>, casing: KeyCasing) -> Result<Self, RowError> {
        Ok(Self {
            end: Percent::ZERO,
            defaults: KeyDefaults {
                width: width.ok_or(RowError::NoWidth)?,
                casing,
            },
            includes: Vec::new(),
            slots: Vec::new(),
        })
    }

    fn key_defaults(&self) -> KeyDefaults {
        self.includes.last().copied().unwrap_or(self.defaults)
    }

    pub fn casing(&self) -> KeyCasing {
        self.key_defaults().casing
    }

    fn place(&mut self, x: Option<Percent>) -> Result<(), RowError> {
        let Some(x) = x else {
            return Ok(());
        };
        let x = if x.is_negative() {
            (Percent::WHOLE + x).max(self.end)
        } else {
            x
        };
        match x.cmp(&self.end) {
            Ordering::Less => return Err(RowError::Overlap { x, end: self.end }),
            Ordering::Equal => {}
            Ordering::Greater => self.slots.push(Slot {
                key: None,
                span: x - self.end,
            }),
        }
        self.end = x;
        Ok(())
    }

    fn width_for(&self, own: Option<Width>) -> Width {
        own.unwrap_or(self.key_defaults().width)
    }

    pub fn push(
        &mut self,
        key: Option<Key>,
        x: Option<Percent>,
        width: Option<Width>,
    ) -> Result<(), RowError> {
        self.place(x)?;
        let x = self.end;
        let span = match self.width_for(width) {
            Width::Share(width) => width,
            Width::FillRight => Percent::WHOLE - x,
        };
        if span <= Percent::ZERO {
            return Err(RowError::NoRoom { x });
        }
        self.slots.push(Slot { key, span });
        self.end = x + span;
        Ok(())
    }

    pub fn enter_include(
        &mut self,
        x: Option<Percent>,
        width: Option<Width>,
        casing: KeyCasing,
    ) -> Result<IncludeDepth, RowError> {
        self.place(x)?;
        let entered = IncludeDepth(self.includes.len());
        let defaults = KeyDefaults {
            width: self.width_for(width),
            casing: casing.combined_with(self.casing()),
        };
        self.includes.push(defaults);
        Ok(entered)
    }

    pub fn leave_include(&mut self, entered: IncludeDepth) {
        self.includes.truncate(entered.0);
    }

    pub fn finish(mut self) -> Result<Vec<Slot>, RowError> {
        let overshoot = self.end - Percent::WHOLE;
        if overshoot <= Percent::ZERO {
            return Ok(self.slots);
        }
        let rounding: Percent = self.slots.iter().map(|_| WRITTEN_WIDTH_ROUNDING).sum();
        match self.slots.last_mut() {
            Some(last) if overshoot <= rounding => {
                last.span = last.span - overshoot;
                Ok(self.slots)
            }
            _ => Err(RowError::TooWide { end: self.end }),
        }
    }
}

#[cfg(test)]
mod tests;
