// SPDX-License-Identifier: GPL-3.0-only
use crate::attributes::AttributedText;
use crate::breaking::{self, LineGraphemes};
use crate::error::TextError;
use crate::faces::{FaceKey, FaceMetrics, StyleIndex, StyleTable};
use crate::placement::{PlacedLine, place_line};
use crate::segments::{self, Grapheme};
use crate::shaping::{self, ShapedGlyph, ShapingInput};
use crate::style::{Direction, ParagraphStyle};
pub use glyphs::ParagraphGlyphs;
use glyphs::{FaceTable, LaidOutFace, LaidOutGlyph};
use lavashell_draw::{DrawError, FiniteScalar, NonNegativeScalar, PositiveScalar, VectorPoint};
use lavashell_draw_fonts::{FontSet, FontSourceError, Lookup};
use std::ops::Range;
use unicode_bidi::{BidiInfo, Level};

mod glyphs;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    range: Range<usize>,
    clusters: Range<usize>,
    top: NonNegativeScalar,
    height: NonNegativeScalar,
    baseline: FiniteScalar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    range: Range<usize>,
    line: usize,
    left: FiniteScalar,
    width: FiniteScalar,
    direction: Direction,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    offset: usize,
    x: FiniteScalar,
    line: usize,
}

#[derive(Clone)]
pub struct Paragraph {
    lines: Vec<Line>,
    clusters: Vec<Cluster>,
    carets: Vec<Caret>,
    words: Vec<usize>,
    length: usize,
    min_intrinsic_width: FiniteScalar,
    max_intrinsic_width: FiniteScalar,
    height: NonNegativeScalar,
    faces: Vec<LaidOutFace>,
    glyphs: Vec<LaidOutGlyph>,
}

struct ShapedEllipsis {
    width: f64,
    metrics: FaceMetrics,
    glyphs: Vec<ShapedGlyph>,
    face: FaceKey,
}

impl Paragraph {
    pub fn layout(
        fonts: &FontSet,
        text: &AttributedText<'_>,
        style: &ParagraphStyle,
    ) -> Result<Lookup<Self>, TextError> {
        let source = text.text();
        if u32::try_from(source.len()).is_err() {
            return Err(TextError::TextTooLong {
                length: source.len(),
            });
        }
        let mut failures = Vec::new();
        let mut styles = StyleTable::new(fonts, text, &mut failures);
        let base = style.direction.level();
        let bidi = BidiInfo::new(source, Some(base));
        let mut graphemes = graphemes(fonts, text, &bidi, &mut styles, &mut failures)?;
        shaping::measure_graphemes(source, &styles, &mut graphemes)?;
        let width = style.width.map(NonNegativeScalar::get);
        let wrapping = breaking::wrap(source, &graphemes, width);
        let mut lines = wrapping.lines;
        if let Some(max_lines) = style.max_lines {
            breaking::truncate(&mut lines, max_lines);
        }
        let ellipsis = match (lines.last_mut(), &style.ellipsis) {
            (Some(last), Some(ellipsis)) if !last.elided.is_empty() => {
                let cut_style = (graphemes.get(..last.shown.end))
                    .and_then(<[Grapheme]>::last)
                    .map_or(StyleTable::BASE, |grapheme| grapheme.face.style());
                let shaped =
                    shape_ellipsis(fonts, &mut styles, cut_style, ellipsis, base, &mut failures)?;
                breaking::make_room(last, &graphemes, width.map(|width| width - shaped.width));
                Some(shaped)
            }
            _ => None,
        };
        let ellipsis_of =
            |line: &LineGraphemes| ellipsis.as_ref().filter(|_| !line.elided.is_empty());
        let mut placed: Vec<PlacedLine> = (lines.iter())
            .map(|line| {
                let width = ellipsis_of(line).map(|ellipsis| ellipsis.width);
                place_line(&bidi, &graphemes, line, width, base)
            })
            .collect();
        let alignment_width = width.unwrap_or_else(|| {
            (placed.iter())
                .map(PlacedLine::content_width)
                .fold(0.0, f64::max)
        });
        for line in &mut placed {
            line.align(style.alignment, alignment_width);
        }
        let mut paragraph = Self {
            lines: Vec::with_capacity(lines.len()),
            clusters: Vec::with_capacity(graphemes.len()),
            carets: Vec::with_capacity(graphemes.len() + lines.len()),
            words: segments::word_boundaries(source),
            length: source.len(),
            min_intrinsic_width: laid_out(wrapping.min_intrinsic_width)?,
            max_intrinsic_width: laid_out(wrapping.max_intrinsic_width)?,
            height: NonNegativeScalar::ZERO,
            faces: Vec::new(),
            glyphs: Vec::new(),
        };
        let mut faces = FaceTable::default();
        let line_height = style.line_height.map(PositiveScalar::get);
        for (line, placed) in lines.iter().zip(&placed) {
            let shown = &graphemes[line.shown.clone()];
            let mut metrics = shown
                .iter()
                .map(|grapheme| face_metrics(&styles, grapheme.face))
                .chain(ellipsis_of(line).map(|ellipsis| ellipsis.metrics))
                .collect::<Vec<_>>();
            if metrics.is_empty() {
                metrics.push(face_metrics(&styles, styles.first_face(StyleTable::BASE)?));
            }
            let all = &graphemes[line.shown.start..line.elided.end];
            let baseline =
                paragraph.push_line(all, placed, line.hard_break, &metrics, line_height)?;
            paragraph.place_glyphs(shown, &placed.boxes, baseline, &styles, &mut faces)?;
            if let (Some(ellipsis), Some(left)) = (ellipsis_of(line), placed.ellipsis_left) {
                let face = faces.index(&styles, ellipsis.face)?;
                paragraph.push_glyphs(face, &ellipsis.glyphs, left, baseline)?;
            }
        }
        paragraph.faces = faces.into_faces();
        Ok(Lookup {
            found: paragraph,
            failures,
        })
    }

    #[must_use]
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    #[must_use]
    pub fn clusters(&self) -> &[Cluster] {
        &self.clusters
    }

    #[must_use]
    pub fn carets(&self) -> &[Caret] {
        &self.carets
    }

    #[must_use]
    pub fn caret_at(&self, offset: usize) -> Option<Caret> {
        (self.carets.iter().rev())
            .find(|caret| caret.offset <= offset)
            .copied()
    }

    #[must_use]
    pub fn offset_at(&self, point: VectorPoint) -> Option<usize> {
        let (x, y) = (point.x(), point.y());
        let line = (self.lines.iter())
            .position(|line| y < line.bottom())
            .unwrap_or(self.lines.len().saturating_sub(1));
        let distance = |caret: &&Caret| (caret.x.get() - x).abs();
        (self.carets.iter())
            .filter(|caret| caret.line == line)
            .min_by(|one, other| distance(one).total_cmp(&distance(other)))
            .map(|caret| caret.offset)
    }

    #[must_use]
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        let after = self.words.partition_point(|&boundary| boundary <= offset);
        let start = after
            .checked_sub(1)
            .and_then(|before| self.words.get(before));
        match (start, self.words.get(after)) {
            (Some(&start), Some(&end)) => start..end,
            _ => self.length..self.length,
        }
    }

    #[must_use]
    pub fn min_intrinsic_width(&self) -> FiniteScalar {
        self.min_intrinsic_width
    }

    #[must_use]
    pub fn max_intrinsic_width(&self) -> FiniteScalar {
        self.max_intrinsic_width
    }

    #[must_use]
    pub fn height(&self) -> NonNegativeScalar {
        self.height
    }

    fn push_line(
        &mut self,
        graphemes: &[Grapheme],
        placed: &PlacedLine,
        hard_break: bool,
        metrics: &[FaceMetrics],
        line_height: Option<f64>,
    ) -> Result<f64, TextError> {
        let index = self.lines.len();
        let start = self.lines.last().map_or(0, |line| line.range.end);
        let end = graphemes
            .last()
            .map_or(start, |grapheme| grapheme.range.end);
        let first_cluster = self.clusters.len();
        for (grapheme, placed) in graphemes.iter().zip(&placed.boxes) {
            self.carets.push(Caret {
                offset: grapheme.range.start,
                x: laid_out(placed.leading_edge())?,
                line: index,
            });
            self.clusters.push(Cluster {
                range: grapheme.range.clone(),
                line: index,
                left: laid_out(placed.left)?,
                width: laid_out(placed.width)?,
                direction: placed.direction,
            });
        }
        if !hard_break {
            self.carets.push(Caret {
                offset: end,
                x: laid_out(placed.end_x)?,
                line: index,
            });
        }
        let largest =
            |extent: fn(&FaceMetrics) -> f64| metrics.iter().map(extent).fold(0.0, f64::max);
        let (ascent, descent, gap) = (
            largest(|metrics| metrics.ascent),
            largest(|metrics| metrics.descent),
            largest(|metrics| metrics.gap),
        );
        let (height, leading) = match line_height {
            Some(height) => (height, height - (ascent + descent)),
            None => (ascent + descent + gap, gap),
        };
        let top = self.height.get();
        let baseline = top + leading / 2.0 + ascent;
        let line = Line {
            range: start..end,
            clusters: first_cluster..self.clusters.len(),
            top: self.height,
            height: NonNegativeScalar::new(height).map_err(beyond_finite_range)?,
            baseline: laid_out(baseline)?,
        };
        self.height = NonNegativeScalar::new(line.bottom()).map_err(beyond_finite_range)?;
        self.lines.push(line);
        Ok(baseline)
    }
}

fn laid_out(value: f64) -> Result<FiniteScalar, TextError> {
    FiniteScalar::new(value).map_err(beyond_finite_range)
}

fn beyond_finite_range(source: DrawError) -> TextError {
    TextError::LaidOutBeyondFiniteRange { source }
}

fn graphemes(
    fonts: &FontSet,
    text: &AttributedText<'_>,
    bidi: &BidiInfo<'_>,
    styles: &mut StyleTable<'_>,
    failures: &mut Vec<FontSourceError>,
) -> Result<Vec<Grapheme>, TextError> {
    let source = text.text();
    let ranges = segments::grapheme_ranges(source);
    let scripts = segments::resolved_scripts(source, &ranges);
    (ranges.into_iter().zip(scripts))
        .map(|(range, script)| {
            let characters = &source[range.clone()];
            let base = characters.chars().find(|character| !character.is_control());
            Ok(Grapheme {
                face: styles.face_mapping(fonts, styles.style_at(range.start), base, failures)?,
                level: bidi.levels[range.start],
                script,
                hard_break: characters
                    .chars()
                    .next()
                    .is_some_and(segments::forces_a_break),
                whitespace: characters.chars().all(char::is_whitespace),
                advance: 0.0,
                glyphs: Vec::new(),
                cluster_graphemes: 1,
                range,
            })
        })
        .collect()
}

fn shape_ellipsis(
    fonts: &FontSet,
    styles: &mut StyleTable<'_>,
    style: StyleIndex,
    ellipsis: &str,
    level: Level,
    failures: &mut Vec<FontSourceError>,
) -> Result<ShapedEllipsis, TextError> {
    let key = styles.face_mapping(fonts, style, ellipsis.chars().next(), failures)?;
    let faces = styles.style(style);
    let face = styles.face(key);
    let input = ShapingInput {
        text: ellipsis,
        before: "",
        after: "",
        level,
        script: None,
        letter_spacing: faces.letter_spacing(),
        features: faces.features(),
    };
    let glyphs = shaping::shape(face, faces.size(), &input)?;
    Ok(ShapedEllipsis {
        width: glyphs.iter().map(|glyph| glyph.advance).sum::<f64>() + input.letter_spacing,
        metrics: face.metrics(faces.size()),
        glyphs,
        face: key,
    })
}

fn face_metrics(styles: &StyleTable<'_>, key: FaceKey) -> FaceMetrics {
    styles.face(key).metrics(styles.style(key.style()).size())
}

impl Line {
    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }

    #[must_use]
    pub fn clusters(&self) -> Range<usize> {
        self.clusters.clone()
    }

    #[must_use]
    pub fn top(&self) -> NonNegativeScalar {
        self.top
    }

    #[must_use]
    pub fn height(&self) -> NonNegativeScalar {
        self.height
    }

    #[must_use]
    pub fn baseline(&self) -> FiniteScalar {
        self.baseline
    }

    fn bottom(&self) -> f64 {
        self.top.get() + self.height.get()
    }
}

impl Cluster {
    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }

    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    #[must_use]
    pub fn left(&self) -> FiniteScalar {
        self.left
    }

    #[must_use]
    pub fn width(&self) -> FiniteScalar {
        self.width
    }

    #[must_use]
    pub fn direction(&self) -> Direction {
        self.direction
    }
}

impl Caret {
    #[must_use]
    pub fn offset(&self) -> usize {
        self.offset
    }

    #[must_use]
    pub fn x(&self) -> FiniteScalar {
        self.x
    }

    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }
}
