// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    color::{Color, ColorInterpolation},
    geometry::Point,
    numbers::count_f64,
    units::{Dp, NumberError},
};

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorStop {
    pub position: f64,
    pub color: Color,
}

impl ColorStop {
    #[must_use]
    pub const fn new(position: f64, color: Color) -> Self {
        Self { position, color }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TileMode {
    #[default]
    Clamp,
    Repeat,
    Mirror,
    Decal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GradientKind {
    Linear {
        from: Point,
        to: Point,
    },
    Radial {
        center: Point,
        radius: Dp,
    },
    Sweep {
        center: Point,
        start: f64,
        end: f64,
    },
    Conical {
        start: Point,
        start_radius: Dp,
        end: Point,
        end_radius: Dp,
    },
}

pub(crate) const MOST_COORDINATES: usize = 6;

impl GradientKind {
    pub(crate) fn coordinates(&self) -> [f64; MOST_COORDINATES] {
        let (x, y) = (|point: Point| point.x.get(), |point: Point| point.y.get());
        match *self {
            Self::Linear { from, to } => [x(from), y(from), x(to), y(to), 0.0, 0.0],
            Self::Radial { center, radius } => [x(center), y(center), radius.get(), 0.0, 0.0, 0.0],
            Self::Sweep { center, start, end } => [x(center), y(center), start, end, 0.0, 0.0],
            Self::Conical {
                start,
                start_radius,
                end,
                end_radius,
            } => [
                x(start),
                y(start),
                start_radius.get(),
                x(end),
                y(end),
                end_radius.get(),
            ],
        }
    }

    pub(crate) fn with_coordinates(&self, numbers: [f64; MOST_COORDINATES]) -> Self {
        let point = |x: f64, y: f64| Point::new(Dp::new(x), Dp::new(y));
        let radius = |length: f64| Dp::new(length).max(Dp::ZERO);
        match (self, numbers) {
            (Self::Linear { .. }, [from_x, from_y, to_x, to_y, _, _]) => Self::Linear {
                from: point(from_x, from_y),
                to: point(to_x, to_y),
            },
            (Self::Radial { .. }, [x, y, length, _, _, _]) => Self::Radial {
                center: point(x, y),
                radius: radius(length),
            },
            (Self::Sweep { .. }, [x, y, start, end, _, _]) => Self::Sweep {
                center: point(x, y),
                start,
                end,
            },
            (Self::Conical { .. }, [start_x, start_y, start_length, end_x, end_y, end_length]) => {
                Self::Conical {
                    start: point(start_x, start_y),
                    start_radius: radius(start_length),
                    end: point(end_x, end_y),
                    end_radius: radius(end_length),
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Gradient {
    pub kind: GradientKind,
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "crate::encoding::sequence")
    )]
    pub stops: Vec<ColorStop>,
    pub tile: TileMode,
    pub interpolation: ColorInterpolation,
}

impl Gradient {
    pub fn new(kind: GradientKind, stops: impl Into<Vec<ColorStop>>) -> Self {
        Self {
            kind,
            stops: stops.into(),
            tile: TileMode::Clamp,
            interpolation: ColorInterpolation::default(),
        }
    }

    pub fn linear(from: Point, to: Point, colors: &[Color]) -> Result<Self, NumberError> {
        let gaps = count_f64(colors.len().saturating_sub(1).max(1))?;
        let stops = (colors.iter().enumerate())
            .map(|(index, color)| Ok(ColorStop::new(count_f64(index)? / gaps, *color)))
            .collect::<Result<Vec<_>, NumberError>>()?;
        Ok(Self::new(GradientKind::Linear { from, to }, stops))
    }

    #[must_use]
    pub fn interpolation(mut self, interpolation: ColorInterpolation) -> Self {
        self.interpolation = interpolation;
        self
    }

    #[must_use]
    pub fn tile(mut self, tile: TileMode) -> Self {
        self.tile = tile;
        self
    }

    #[must_use]
    pub fn translated(mut self, offset: Point) -> Self {
        let shift = |p: Point| p.offset(offset.x, offset.y);
        self.kind = match self.kind {
            GradientKind::Linear { from, to } => GradientKind::Linear {
                from: shift(from),
                to: shift(to),
            },
            GradientKind::Radial { center, radius } => GradientKind::Radial {
                center: shift(center),
                radius,
            },
            GradientKind::Sweep { center, start, end } => GradientKind::Sweep {
                center: shift(center),
                start,
                end,
            },
            GradientKind::Conical {
                start,
                start_radius,
                end,
                end_radius,
            } => GradientKind::Conical {
                start: shift(start),
                start_radius,
                end: shift(end),
                end_radius,
            },
        };
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radial_gradient_places_its_first_three_coordinates_with_a_radius_of_zero_or_more() {
        let kind = GradientKind::Radial {
            center: Point::new(Dp::ZERO, Dp::ZERO),
            radius: Dp::new(4.0),
        };
        assert_eq!(kind.coordinates(), [0.0, 0.0, 4.0, 0.0, 0.0, 0.0]);
        assert_eq!(
            kind.with_coordinates([1.0, 2.0, -3.0, 0.0, 0.0, 0.0]),
            GradientKind::Radial {
                center: Point::new(Dp::new(1.0), Dp::new(2.0)),
                radius: Dp::ZERO,
            }
        );
    }
}
