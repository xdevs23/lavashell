// SPDX-License-Identifier: GPL-3.0-only
use super::{FontSize, TextStyle};
use crate::platform::LayoutDirection;
use icu_properties::CodePointMapData;
use icu_properties::props::BidiClass;

impl<S: FontSize> TextStyle<S> {
    #[must_use]
    pub fn paragraph_direction(&self, text: &str) -> LayoutDirection {
        first_strong_direction(text).unwrap_or(self.layout_direction)
    }
}

fn first_strong_direction(text: &str) -> Option<LayoutDirection> {
    let classes = CodePointMapData::<BidiClass>::new();
    let mut open_isolates = 0_usize;
    for class in text.chars().map(|character| classes.get(character)) {
        match class {
            BidiClass::LeftToRightIsolate
            | BidiClass::RightToLeftIsolate
            | BidiClass::FirstStrongIsolate => open_isolates += 1,
            BidiClass::PopDirectionalIsolate => open_isolates = open_isolates.saturating_sub(1),
            _ if open_isolates > 0 => {}
            BidiClass::LeftToRight => return Some(LayoutDirection::LeftToRight),
            BidiClass::RightToLeft | BidiClass::ArabicLetter => {
                return Some(LayoutDirection::RightToLeft);
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
