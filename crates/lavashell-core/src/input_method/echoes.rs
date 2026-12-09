// SPDX-License-Identifier: GPL-3.0-only
use super::SurroundingText;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedText {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

impl ExpectedText {
    #[must_use]
    pub fn collapsed(text: String, at: usize) -> Self {
        Self {
            text,
            cursor: at,
            anchor: at,
        }
    }

    #[must_use]
    pub fn shows(&self, seen: &SurroundingText) -> bool {
        self.text == seen.text() && (self.cursor, self.anchor) == (seen.cursor(), seen.anchor())
    }
}

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EchoRecognition {
    Echo,
    Unexpected,
}

#[derive(Debug, Default)]
pub struct Echoes(VecDeque<ExpectedText>);

impl Echoes {
    pub fn expect(&mut self, states: impl IntoIterator<Item = ExpectedText>) {
        for state in states {
            if self.0.back() != Some(&state) {
                self.0.push_back(state);
            }
        }
    }

    pub fn recognize(&mut self, seen: &SurroundingText) -> EchoRecognition {
        match self.0.iter().position(|state| state.shows(seen)) {
            Some(echoed) => {
                self.0 = self.0.split_off(echoed);
                EchoRecognition::Echo
            }
            None => EchoRecognition::Unexpected,
        }
    }

    pub fn forget(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests;
