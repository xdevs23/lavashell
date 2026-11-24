// SPDX-License-Identifier: GPL-3.0-only
use std::cmp::Ordering;

use lavashell_keyboard_layout::{Key, Percent, Slot};
use thiserror::Error;

use super::spec::Width;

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

pub struct Row {
    end: Percent,
    widths: Vec<Width>,
    slots: Vec<Slot>,
}

impl Row {
    pub fn new(width: Option<Width>) -> Result<Self, RowError> {
        Ok(Self {
            end: Percent::ZERO,
            widths: vec![width.ok_or(RowError::NoWidth)?],
            slots: Vec::new(),
        })
    }

    fn place(&mut self, x: Option<Percent>) -> Result<Percent, RowError> {
        let Some(x) = x else {
            return Ok(self.end);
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
        Ok(x)
    }

    fn width_for(&self, own: Option<Width>) -> Result<Width, RowError> {
        own.or(self.widths.last().copied()).ok_or(RowError::NoWidth)
    }

    pub fn push(
        &mut self,
        key: Option<Key>,
        x: Option<Percent>,
        width: Option<Width>,
    ) -> Result<(), RowError> {
        let x = self.place(x)?;
        let span = match self.width_for(width)? {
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
    ) -> Result<(), RowError> {
        let _start = self.place(x)?;
        let width = self.width_for(width)?;
        self.widths.push(width);
        Ok(())
    }

    pub fn leave_include(&mut self) {
        let _included_width = self.widths.pop();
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
