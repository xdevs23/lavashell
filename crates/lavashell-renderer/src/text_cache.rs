// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::*;
use lavashell_draw::FrameCache;
use lavashell_draw_text::Paragraph;

#[derive(Default)]
pub(crate) struct TextCache {
    paragraphs: FrameCache<ParagraphKey, Option<Paragraph>>,
}

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct ParagraphKey {
    text: String,
    family: String,
    features: FontFeatures,
    size: u64,
    weight: FontWeight,
    max_lines: Option<usize>,
    letter_spacing: u64,
    line_height: Option<u64>,
    alignment: TextAlignment,
    layout_direction: LayoutDirection,
    spans: Vec<TextSpan>,
    width: u64,
}

impl TextCache {
    pub fn start_frame(&mut self) {
        self.paragraphs.start_frame();
    }

    pub fn paragraph(
        &mut self,
        key: ParagraphKey,
        lay_out: impl FnOnce() -> Option<Paragraph>,
    ) -> Option<&Paragraph> {
        self.paragraphs
            .get_or_insert_with(key, |_| lay_out())
            .as_ref()
    }
}

impl ParagraphKey {
    pub fn new(text: &str, style: &TextStyle<Dp>, width: Dp) -> Self {
        let TextStyle {
            size,
            color: _color_leaves_the_layout_unchanged,
            family,
            features,
            weight,
            max_lines,
            letter_spacing,
            line_height,
            alignment,
            layout_direction,
            spans,
        } = style;
        Self {
            text: text.to_owned(),
            family: family.clone(),
            features: features.clone(),
            size: size.get().to_bits(),
            weight: *weight,
            max_lines: *max_lines,
            letter_spacing: letter_spacing.get().to_bits(),
            line_height: line_height.map(|height| height.get().get().to_bits()),
            alignment: *alignment,
            layout_direction: *layout_direction,
            spans: spans.clone(),
            width: width.get().to_bits(),
        }
    }
}

#[cfg(test)]
mod tests;
