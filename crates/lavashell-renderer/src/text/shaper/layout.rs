// SPDX-License-Identifier: GPL-3.0-only
use crate::failure::{DrawFailure, Failures};
use crate::fonts::LoadedFonts;
use lavashell_core::prelude::{
    Dp, FontFeatures, FontWeight, HorizontalAlignment, LayoutDirection, TextStyle,
};
use lavashell_core::scene::ELLIPSIS;
use lavashell_draw::{
    DrawError, FiniteScalar, NonNegativeScalar, PositiveScalar, narrow_f64_to_f32,
};
use lavashell_draw_fonts::{FaceStyle, FaceWeight, Slope};
use lavashell_draw_text::{
    AttributedText, Direction, FeatureSetting, FeatureTag, HorizontalAlignment as Alignment,
    Paragraph, ParagraphStyle, TextAttributes, TextError,
};
use std::num::NonZeroUsize;

pub(super) fn lay_out(
    fonts: &LoadedFonts,
    failures: &Failures,
    text: &str,
    style: &TextStyle<Dp>,
    width: Dp,
) -> Option<Paragraph> {
    let inputs = attributed_text(fonts, failures, text, style)
        .and_then(|attributed| Ok((attributed, paragraph_style(text, style, width)?)));
    let (attributed, paragraph_style) = inputs
        .inspect_err(|error| failures.record_caused(error.into(), error))
        .ok()?;
    match Paragraph::layout(fonts.set(), &attributed, &paragraph_style) {
        Ok(laid_out) => {
            fonts.record(&laid_out.failures);
            Some(laid_out.found)
        }
        Err(error) => {
            failures.record_caused(failure_of(&error), &error);
            None
        }
    }
}

fn attributed_text<'t>(
    fonts: &LoadedFonts,
    failures: &Failures,
    text: &'t str,
    style: &TextStyle<Dp>,
) -> Result<AttributedText<'t>, DrawError> {
    let size = PositiveScalar::new(style.size.get())?;
    let letter_spacing = FiniteScalar::new(style.letter_spacing.to_dp(style.size).get())?;
    let attributes_of =
        |family: &str, weight: FontWeight, slope: Slope, features: &FontFeatures| {
            Ok(TextAttributes {
                families: fonts.families(family),
                style: FaceStyle {
                    weight: FaceWeight::new(narrow_f64_to_f32(weight.get())?),
                    slope,
                },
                size,
                letter_spacing,
                features: feature_settings(features),
            })
        };
    let base = attributes_of(&style.family, style.weight, Slope::Upright, &style.features)?;
    let mut attributed = AttributedText::new(text, base);
    for span in &style.spans {
        let slope = if span.italic {
            Slope::Italic
        } else {
            Slope::Upright
        };
        let family = span.family.as_deref().unwrap_or(&style.family);
        let features = span.features.as_ref().unwrap_or(&style.features);
        let span_attributes =
            attributes_of(family, span.weight.unwrap_or(style.weight), slope, features)?;
        if let Err(misplaced) = attributed.add_span(span.range.clone(), span_attributes) {
            failures.record_caused(DrawFailure::MisplacedTextSpan, &misplaced);
        }
    }
    Ok(attributed)
}

fn feature_settings(features: &FontFeatures) -> Vec<FeatureSetting> {
    (features.iter())
        .map(|feature| FeatureSetting {
            feature: FeatureTag(feature.tag.get()),
            value: feature.value,
        })
        .collect()
}

fn paragraph_style(
    text: &str,
    style: &TextStyle<Dp>,
    width: Dp,
) -> Result<ParagraphStyle, DrawError> {
    let width = (width != Dp::INFINITY)
        .then(|| NonNegativeScalar::new(width.get()))
        .transpose()?;
    let line_height = (style.line_height)
        .map(|height| PositiveScalar::new(height.get().get()))
        .transpose()?;
    Ok(ParagraphStyle {
        width,
        alignment: match style.alignment.horizontal(style.layout_direction) {
            HorizontalAlignment::Left => Alignment::Left,
            HorizontalAlignment::Center => Alignment::Center,
            HorizontalAlignment::Right => Alignment::Right,
        },
        direction: match style.paragraph_direction(text) {
            LayoutDirection::LeftToRight => Direction::LeftToRight,
            LayoutDirection::RightToLeft => Direction::RightToLeft,
        },
        line_height,
        max_lines: style.max_lines.and_then(NonZeroUsize::new),
        ellipsis: style.max_lines.map(|_| ELLIPSIS.to_owned()),
    })
}

pub(crate) fn failure_of(error: &TextError) -> DrawFailure {
    match error {
        TextError::NoFace { .. } => DrawFailure::NoFamily,
        TextError::GeometryOverflow { source } | TextError::LaidOutBeyondFiniteRange { source } => {
            source.into()
        }
        TextError::TextTooLong { .. } => DrawFailure::TextTooLong,
        TextError::FaceIdsUsedUp => DrawFailure::FaceIds,
        TextError::Shape { .. } => DrawFailure::TextShaping,
        TextError::PaintColorGlyph { .. } | TextError::PaintBitmapGlyph { .. } => {
            DrawFailure::ColorGlyph
        }
    }
}
