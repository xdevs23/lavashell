// SPDX-License-Identifier: GPL-3.0-only
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartialCharacter {
    Covered,
    Excluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Walked {
    pub byte: usize,
    pub units: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utf16Selection {
    pub selection: Range<u32>,
    pub composing: Option<Range<u32>>,
}

impl Utf16Selection {
    #[must_use]
    pub fn of(
        text: &str,
        anchor: usize,
        cursor: usize,
        composing: Option<&Range<usize>>,
    ) -> Option<Self> {
        let composing = match composing {
            Some(region) => Some(utf16_range(text, region.start, region.end)?),
            None => None,
        };
        Some(Self {
            selection: utf16_range(text, anchor, cursor)?,
            composing,
        })
    }
}

fn utf16_width(character: char) -> u32 {
    if character.len_utf16() == 1 { 1 } else { 2 }
}

#[must_use]
pub fn utf16_length(text: &str) -> Option<u32> {
    (text.chars().map(utf16_width)).try_fold(0_u32, u32::checked_add)
}

fn utf16_range(text: &str, start: usize, end: usize) -> Option<Range<u32>> {
    Some(utf16_length(&text[..start])?..utf16_length(&text[..end])?)
}

fn walk_forward(text: &str, from: usize, units: u32, partial: PartialCharacter) -> Walked {
    walk(text[from..].chars(), from, units, partial, |byte, width| {
        byte + width
    })
}

#[must_use]
pub fn walk_backward(text: &str, from: usize, units: u32, partial: PartialCharacter) -> Walked {
    walk(
        text[..from].chars().rev(),
        from,
        units,
        partial,
        |byte, width| byte - width,
    )
}

#[must_use]
pub fn forward(text: &str, from: usize, units: u32, partial: PartialCharacter) -> usize {
    walk_forward(text, from, units, partial).byte
}

#[must_use]
pub fn backward(text: &str, from: usize, units: u32, partial: PartialCharacter) -> usize {
    walk_backward(text, from, units, partial).byte
}

#[must_use]
pub fn byte_at(text: &str, units: u32) -> Option<usize> {
    let walked = walk_forward(text, 0, units, PartialCharacter::Excluded);
    (walked.units == units || walked.byte < text.len()).then_some(walked.byte)
}

#[must_use]
pub fn clamped_byte_at(text: &str, units: u32) -> usize {
    forward(text, 0, units, PartialCharacter::Excluded)
}

#[must_use]
pub fn forward_code_points(text: &str, from: usize, count: u32) -> usize {
    (text[from..].char_indices())
        .nth(count_of(count))
        .map_or(text.len(), |(offset, ..)| from + offset)
}

#[must_use]
pub fn backward_code_points(text: &str, from: usize, count: u32) -> usize {
    match count.checked_sub(1) {
        None => from,
        Some(before_last) => (text[..from].char_indices().rev())
            .nth(count_of(before_last))
            .map_or(0, |(offset, ..)| offset),
    }
}

fn count_of(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

fn walk(
    characters: impl Iterator<Item = char>,
    from: usize,
    units: u32,
    partial: PartialCharacter,
    step: impl Fn(usize, usize) -> usize,
) -> Walked {
    let mut walked = Walked {
        byte: from,
        units: 0,
    };
    for character in characters {
        let width = utf16_width(character);
        let left = units - walked.units;
        if left == 0 || (width > left && partial == PartialCharacter::Excluded) {
            break;
        }
        walked = Walked {
            byte: step(walked.byte, character.len_utf8()),
            units: walked.units + width.min(left),
        };
    }
    walked
}

#[cfg(test)]
mod tests;
