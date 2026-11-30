// SPDX-License-Identifier: GPL-3.0-only
use super::geometry;
use crate::error::ColorGlyphError;
use lavashell_draw::{
    DrawError, FiniteScalar, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, InterpolationSpace, NonNegativeScalar, Paint, PositiveScalar, SweepDirection,
    UnitInterval, VectorPoint, WorkingColor,
};
use skrifa::font::glyph::color::{Brush, Color, ColorStop, Extend};
use skrifa::raw::types::Point;
use std::sync::Arc;

// https://learn.microsoft.com/en-us/typography/opentype/spec/colr#color-references-colorstop-and-colorline
const FOREGROUND_PALETTE_INDEX: u16 = 0xFFFF;

#[derive(Clone, Copy)]
pub(super) enum ColorValue {
    Palette(WorkingColor),
    Foreground { alpha: UnitInterval },
}

pub(super) enum ColorFill {
    Solid(ColorValue),
    Gradient {
        kind: GradientKind,
        first: PlacedColor,
        rest: Vec<PlacedColor>,
        extend: GradientExtend,
    },
}

type PlacedColor = (UnitInterval, ColorValue);

impl ColorValue {
    fn of(palette: &[Color], index: u16, alpha: f32) -> Result<Self, ColorGlyphError> {
        let alpha = UnitInterval::new(f64::from(alpha)).map_err(geometry)?;
        if index == FOREGROUND_PALETTE_INDEX {
            return Ok(Self::Foreground { alpha });
        }
        let color = (palette.get(usize::from(index)))
            .ok_or(ColorGlyphError::MissingPaletteColor { index })?;
        let opaque = WorkingColor::from_srgb_u8(color.red, color.green, color.blue, color.alpha);
        Ok(Self::Palette(faded(opaque, alpha).map_err(geometry)?))
    }

    fn color(self, foreground: WorkingColor) -> Result<WorkingColor, DrawError> {
        match self {
            Self::Palette(color) => Ok(color),
            Self::Foreground { alpha } => faded(foreground, alpha),
        }
    }
}

impl ColorFill {
    pub fn of(brush: &Brush<'_>, palette: &[Color]) -> Result<Self, ColorGlyphError> {
        let (kind, color_stops, extend) = match *brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => return Ok(Self::Solid(ColorValue::of(palette, palette_index, alpha)?)),
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => {
                if let [only] = color_stops {
                    return ColorValue::of(palette, only.palette_index, only.alpha)
                        .map(Self::Solid);
                }
                let kind = GradientKind::Linear {
                    start: point(p0)?,
                    end: point(p1)?,
                };
                (kind, color_stops, extend)
            }
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => {
                let radius = |r: f32| NonNegativeScalar::new(f64::from(r)).map_err(geometry);
                let kind = GradientKind::TwoPointConical {
                    start_center: point(c0)?,
                    start_radius: radius(r0)?,
                    end_center: point(c1)?,
                    end_radius: radius(r1)?,
                };
                (kind, color_stops, extend)
            }
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => {
                let radians = |degrees: f32| f64::from(degrees).to_radians();
                let (turn, direction) = if end_angle >= start_angle {
                    (end_angle - start_angle, SweepDirection::Clockwise)
                } else {
                    (start_angle - end_angle, SweepDirection::Counterclockwise)
                };
                let kind = GradientKind::Sweep {
                    center: point(c0)?,
                    start_angle: FiniteScalar::new(radians(start_angle)).map_err(geometry)?,
                    span: PositiveScalar::new(radians(turn)).map_err(geometry)?,
                    direction,
                };
                (kind, color_stops, extend)
            }
        };
        let [first, rest @ ..] = color_stops else {
            return Err(ColorGlyphError::GradientWithoutStops);
        };
        Ok(Self::Gradient {
            kind,
            first: stop_of(first, palette)?,
            rest: (rest.iter())
                .map(|stop| stop_of(stop, palette))
                .collect::<Result<_, _>>()?,
            extend: extend_of(extend)?,
        })
    }

    pub fn paint(&self, foreground: WorkingColor) -> Result<Paint, DrawError> {
        match self {
            Self::Solid(color) => Ok(Paint::solid(color.color(foreground)?)),
            Self::Gradient {
                kind,
                first,
                rest,
                extend,
            } => {
                let stop = |&(position, color): &PlacedColor| {
                    Ok::<_, DrawError>(GradientStop::new(position, color.color(foreground)?))
                };
                let rest = rest.iter().map(stop).collect::<Result<_, _>>()?;
                let stops = GradientStops::new(stop(first)?, rest)?;
                let spec = GradientSpec::new(*kind, stops, *extend, InterpolationSpace::Srgb)?;
                Ok(Paint::gradient(Arc::new(spec)))
            }
        }
    }
}

fn stop_of(stop: &ColorStop, palette: &[Color]) -> Result<PlacedColor, ColorGlyphError> {
    let position = UnitInterval::new(f64::from(stop.offset)).map_err(geometry)?;
    Ok((
        position,
        ColorValue::of(palette, stop.palette_index, stop.alpha)?,
    ))
}

const fn extend_of(extend: Extend) -> Result<GradientExtend, ColorGlyphError> {
    match extend {
        Extend::Pad => Ok(GradientExtend::Clamp),
        Extend::Repeat => Ok(GradientExtend::Repeat),
        Extend::Reflect => Ok(GradientExtend::Mirror),
        Extend::Unknown => Err(ColorGlyphError::UnknownExtend),
    }
}

fn faded(color: WorkingColor, alpha: UnitInterval) -> Result<WorkingColor, DrawError> {
    Ok(WorkingColor::new(
        color.rgb(),
        UnitInterval::new(color.alpha().get() * alpha.get())?,
    ))
}

fn point(point: Point<f32>) -> Result<VectorPoint, ColorGlyphError> {
    VectorPoint::new(f64::from(point.x), f64::from(point.y)).map_err(geometry)
}
