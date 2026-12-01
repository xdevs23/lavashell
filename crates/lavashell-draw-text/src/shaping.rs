// SPDX-License-Identifier: GPL-3.0-only
use crate::attributes::TextAttributes;
use crate::error::TextError;
use crate::faces::{ChosenFace, StyleTable};
use crate::segments::{Grapheme, float_of_count};
use harfrust::{Buffer, BufferFlags, Direction, Feature, Script, ShapeOptions, ShaperFont, Tag};
use std::collections::BTreeMap;
use unicode_bidi::Level;

pub(crate) struct ShapingInput<'t> {
    pub text: &'t str,
    pub before: &'t str,
    pub after: &'t str,
    pub level: Level,
    pub script: Option<Script>,
    pub letter_spacing: f64,
    pub features: &'t [Feature],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
    pub cluster: usize,
    pub glyph: u32,
    pub advance: f64,
    pub x_offset: f64,
    pub y_offset: f64,
}

pub(crate) fn shape(
    face: &ChosenFace,
    size: f64,
    input: &ShapingInput<'_>,
) -> Result<Vec<ShapedGlyph>, TextError> {
    let mut buffer = Buffer::new();
    buffer.push_str(input.text);
    buffer.set_pre_context(input.before);
    buffer.set_post_context(input.after);
    buffer.set_direction(if input.level.is_rtl() {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    });
    buffer.set_script(input.script);
    buffer.guess_segment_properties();
    let mut flags = BufferFlags::empty();
    flags.set(BufferFlags::BEGINNING_OF_TEXT, input.before.is_empty());
    flags.set(BufferFlags::END_OF_TEXT, input.after.is_empty());
    buffer.set_flags(flags);
    let options = ShapeOptions::new().features(input.features);
    harfrust::shape(&ShaperFont::new(&face.font), &mut buffer, options)
        .map_err(|source| TextError::Shape { source })?;
    let scale = face.units_to_size(size);
    (buffer.glyph_infos().iter().zip(buffer.glyph_positions()))
        .map(|(info, position)| {
            Ok(ShapedGlyph {
                cluster: usize::try_from(info.cluster).map_err(|_beyond_addresses| {
                    TextError::TextTooLong {
                        length: input.text.len(),
                    }
                })?,
                glyph: info.glyph_id,
                advance: f64::from(position.x_advance) * scale,
                x_offset: f64::from(position.x_offset) * scale,
                y_offset: f64::from(position.y_offset) * scale,
            })
        })
        .collect()
}

pub(crate) fn features_of(attributes: &TextAttributes) -> Vec<Feature> {
    // https://www.w3.org/TR/css-text-3/#letter-spacing-property
    let without_ligatures = (attributes.letter_spacing.get() != 0.0)
        .then_some([b"liga", b"clig"].map(|tag| Feature::new(Tag::new(tag), 0, ..)))
        .into_iter()
        .flatten();
    // https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#feature-precedence
    let requested = (attributes.features.iter())
        .map(|setting| Feature::new(Tag::new(&setting.feature.0), setting.value, ..));
    without_ligatures.chain(requested).collect()
}

pub(crate) fn measure_graphemes(
    text: &str,
    styles: &StyleTable<'_>,
    graphemes: &mut [Grapheme],
) -> Result<(), TextError> {
    for run in graphemes.chunk_by_mut(Grapheme::shapes_with) {
        let (Some(first), Some(last)) = (run.first(), run.last()) else {
            continue;
        };
        if first.hard_break {
            continue;
        }
        let faces = styles.style(first.face.style());
        let range = first.range.start..last.range.end;
        let input = ShapingInput {
            text: &text[range.clone()],
            before: &text[..range.start],
            after: &text[range.end..],
            level: first.level,
            script: first.script,
            letter_spacing: faces.letter_spacing(),
            features: faces.features(),
        };
        let glyphs = shape(styles.face(first.face), faces.size(), &input)?;
        share_advances(&glyphs, range.start, range.end, run)?;
        for grapheme in run.iter_mut() {
            grapheme.advance += input.letter_spacing;
        }
    }
    Ok(())
}

fn share_advances(
    glyphs: &[ShapedGlyph],
    offset: usize,
    end: usize,
    graphemes: &mut [Grapheme],
) -> Result<(), TextError> {
    let mut clusters = BTreeMap::<usize, Vec<ShapedGlyph>>::new();
    for glyph in glyphs {
        clusters
            .entry(offset + glyph.cluster)
            .or_default()
            .push(*glyph);
    }
    let ends = clusters.keys().skip(1).copied().chain([end]);
    for ((&start, cluster), end) in clusters.iter().zip(ends) {
        let first = graphemes.partition_point(|grapheme| grapheme.range.start < start);
        let last = graphemes.partition_point(|grapheme| grapheme.range.start < end);
        let sharing = if first < last {
            first..last
        } else {
            first.saturating_sub(1)..first
        };
        let Some(sharing) = (graphemes.get_mut(sharing)).filter(|sharing| !sharing.is_empty())
        else {
            continue;
        };
        let advance: f64 = cluster.iter().map(|glyph| glyph.advance).sum();
        let share = advance / float_of_count(sharing.len())?;
        let count = sharing.len();
        for grapheme in sharing.iter_mut() {
            grapheme.advance += share;
        }
        if let Some(owner) = sharing.first_mut() {
            owner.glyphs.extend_from_slice(cluster);
            owner.cluster_graphemes = owner.cluster_graphemes.max(count);
        }
    }
    Ok(())
}
