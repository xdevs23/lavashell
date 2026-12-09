// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::SurroundingText;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AppState {
    pub(super) text: String,
    pub(super) cursor: usize,
    pub(super) anchor: usize,
}

impl AppState {
    pub(super) fn collapsed(text: String, at: usize) -> Self {
        Self {
            text,
            cursor: at,
            anchor: at,
        }
    }

    pub(super) fn shows(&self, seen: &SurroundingText) -> bool {
        self.text == seen.text() && (self.cursor, self.anchor) == (seen.cursor(), seen.anchor())
    }
}

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Recognized {
    Echo,
    Unexpected,
}

#[derive(Default)]
pub(super) struct Echoes(VecDeque<AppState>);

impl Echoes {
    pub(super) fn expect(&mut self, states: impl IntoIterator<Item = AppState>) {
        for state in states {
            if self.0.back() != Some(&state) {
                self.0.push_back(state);
            }
        }
    }

    pub(super) fn recognize(&mut self, seen: &SurroundingText) -> Recognized {
        match self.0.iter().position(|state| state.shows(seen)) {
            Some(echoed) => {
                self.0 = self.0.split_off(echoed);
                Recognized::Echo
            }
            None => Recognized::Unexpected,
        }
    }

    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests;
