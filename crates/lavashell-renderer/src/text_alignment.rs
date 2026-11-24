// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::{Dp, HorizontalAlignment, LayoutDirection, TextStyle};
use skia_safe::textlayout::{ParagraphStyle, TextAlign, TextDirection};

pub(crate) fn apply(text: &str, style: &TextStyle<Dp>, paragraph: &mut ParagraphStyle) {
    let alignment = style.alignment.horizontal(style.layout_direction);
    let _paragraph_style_returned_for_chaining = paragraph.set_text_align(match alignment {
        HorizontalAlignment::Left => TextAlign::Left,
        HorizontalAlignment::Center => TextAlign::Center,
        HorizontalAlignment::Right => TextAlign::Right,
    });
    let _paragraph_style_returned_for_chaining =
        paragraph.set_text_direction(match style.paragraph_direction(text) {
            LayoutDirection::LeftToRight => TextDirection::LTR,
            LayoutDirection::RightToLeft => TextDirection::RTL,
        });
}

#[cfg(test)]
mod tests;
