// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{DrawError, GlyphFaceId};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::ops::Range;
use std::{error, fmt};

#[derive(Debug)]
pub enum TextError {
    NoFace {
        families: Vec<String>,
    },
    TextTooLong {
        length: usize,
    },
    Shape {
        source: harfrust::ShapeError,
    },
    GeometryOverflow {
        source: DrawError,
    },
    LaidOutBeyondFiniteRange {
        source: DrawError,
    },
    FaceIdsUsedUp,
    PaintColorGlyph {
        glyph: u32,
        source: ColorGlyphError,
    },
    PaintBitmapGlyph {
        glyph: u32,
        source: BitmapGlyphError,
    },
}

#[derive(Debug)]
pub enum BitmapGlyphError {
    Decode {
        source: lavashell_draw_image::ImageFileError,
    },
    ImageIdsUsedUp,
    Pixels {
        source: DrawError,
    },
    Geometry {
        source: DrawError,
    },
}

#[derive(Debug)]
pub enum ColorGlyphError {
    Paint {
        source: skrifa::font::Error,
    },
    DrawClipOutline {
        glyph: u32,
        source: skrifa::font::Error,
    },
    MissingClipOutline {
        glyph: u32,
    },
    MissingPaletteColor {
        index: u16,
    },
    UnknownCompositeMode,
    UnknownExtend,
    GradientWithoutStops,
    Geometry {
        source: DrawError,
    },
}

#[derive(Debug)]
pub enum GlyphMaskError {
    UnknownFace {
        face: GlyphFaceId,
    },
    DrawOutline {
        glyph: u32,
        source: skrifa::font::Error,
    },
    OutlineGeometry {
        glyph: u32,
        source: DrawError,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MisplacedSpan {
    pub range: Range<usize>,
    pub fault: SpanFault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanFault {
    Empty,
    OutsideText,
    SplitsCharacter,
    OverlapsEarlierSpan,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoFace { families } => write!(
                f,
                "no font face is found for the families {families:?} or for the default family"
            ),
            Self::TextTooLong { length } => write!(
                f,
                "the text of {length} bytes is longer than shaping can address"
            ),
            Self::Shape { .. } => f.write_str("the text cannot be shaped with its font"),
            Self::GeometryOverflow { .. } => {
                f.write_str("the glyphs of the text cannot be placed in the finite range")
            }
            Self::LaidOutBeyondFiniteRange { .. } => {
                f.write_str("the laid out text extends beyond the finite range")
            }
            Self::FaceIdsUsedUp => {
                f.write_str("every number for a glyph face in this process is in use")
            }
            Self::PaintColorGlyph { glyph, .. } => {
                write!(f, "the colour glyph {glyph} cannot be painted")
            }
            Self::PaintBitmapGlyph { glyph, .. } => {
                write!(f, "the bitmap glyph {glyph} cannot be painted")
            }
        }
    }
}

impl error::Error for TextError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Shape { source } => Some(source),
            Self::PaintColorGlyph { source, .. } => Some(source),
            Self::PaintBitmapGlyph { source, .. } => Some(source),
            Self::GeometryOverflow { source } | Self::LaidOutBeyondFiniteRange { source } => {
                Some(source)
            }
            Self::NoFace { .. } | Self::TextTooLong { .. } | Self::FaceIdsUsedUp => None,
        }
    }
}

impl fmt::Display for MisplacedSpan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Range { start, end } = self.range;
        let fault = match self.fault {
            SpanFault::Empty => "is empty",
            SpanFault::OutsideText => "reaches beyond the text",
            SpanFault::SplitsCharacter => "starts or ends inside a character",
            SpanFault::OverlapsEarlierSpan => "overlaps an earlier span",
        };
        write!(f, "the text span over the bytes {start}..{end} {fault}")
    }
}

impl error::Error for MisplacedSpan {}

impl fmt::Display for GlyphMaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFace { face } => {
                write!(
                    f,
                    "the face {face:?} was never laid out, so it has no glyphs"
                )
            }
            Self::DrawOutline { glyph, .. } => {
                write!(
                    f,
                    "the outline of glyph {glyph} cannot be read from its font"
                )
            }
            Self::OutlineGeometry { glyph, .. } => {
                write!(
                    f,
                    "the outline of glyph {glyph} lies beyond the finite range"
                )
            }
        }
    }
}

impl error::Error for GlyphMaskError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::UnknownFace { .. } => None,
            Self::DrawOutline { source, .. } => Some(source),
            Self::OutlineGeometry { source, .. } => Some(source),
        }
    }
}

impl NamesNextStep for GlyphMaskError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::UnknownFace { .. } => NextStep::ReportTheFailure,
            Self::DrawOutline { .. } => NextStep::ReplaceTheFontFile,
            Self::OutlineGeometry { source, .. } => source.next_step(),
        }
    }
}

impl fmt::Display for ColorGlyphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paint { .. } => f.write_str("the paint graph of the glyph cannot be read"),
            Self::DrawClipOutline { glyph, .. } => {
                write!(f, "the outline of the clip glyph {glyph} cannot be read")
            }
            Self::MissingClipOutline { glyph } => {
                write!(f, "the clip glyph {glyph} has no outline")
            }
            Self::MissingPaletteColor { index } => {
                write!(f, "the first palette of the font has no colour {index}")
            }
            Self::UnknownCompositeMode => f.write_str("a layer composites by an unknown mode"),
            Self::UnknownExtend => f.write_str("a gradient extends by an unknown rule"),
            Self::GradientWithoutStops => f.write_str("a gradient has no colour stops"),
            Self::Geometry { .. } => {
                f.write_str("the geometry of the glyph lies beyond what drawing accepts")
            }
        }
    }
}

impl error::Error for ColorGlyphError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Paint { source } | Self::DrawClipOutline { source, .. } => Some(source),
            Self::Geometry { source } => Some(source),
            Self::MissingClipOutline { .. }
            | Self::MissingPaletteColor { .. }
            | Self::UnknownCompositeMode
            | Self::UnknownExtend
            | Self::GradientWithoutStops => None,
        }
    }
}

impl fmt::Display for BitmapGlyphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode { .. } => f.write_str("the image of the bitmap glyph cannot be decoded"),
            Self::ImageIdsUsedUp => {
                f.write_str("every number for a decoded image in this process is in use")
            }
            Self::Pixels { .. } => {
                f.write_str("the pixels of the bitmap glyph are not working colours")
            }
            Self::Geometry { .. } => {
                f.write_str("the bitmap glyph is placed beyond the finite range")
            }
        }
    }
}

impl error::Error for BitmapGlyphError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Decode { source } => Some(source),
            Self::Pixels { source } | Self::Geometry { source } => Some(source),
            Self::ImageIdsUsedUp => None,
        }
    }
}
