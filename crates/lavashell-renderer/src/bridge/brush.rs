// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use super::color::working_color;
use super::geometry::point;
use lavashell_core::color::{ColorInterpolation, HuePath as SceneHuePath};
use lavashell_core::gradient::{ColorStop, Gradient, GradientKind as SceneKind, TileMode};
use lavashell_core::prelude::Brush as SceneBrush;
use lavashell_draw::{
    DrawError, FiniteScalar, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, HuePath, InterpolationSpace, NonNegativeScalar, Paint, PositiveScalar,
    SweepDirection, UnitInterval,
};
use std::sync::Arc;

pub(crate) fn paint(brush: &SceneBrush) -> Result<Option<Paint>, BridgeError> {
    match brush {
        SceneBrush::Solid(color) => Ok(Some(Paint::solid(working_color(*color)?))),
        SceneBrush::Gradient(gradient) => gradient_paint(gradient),
    }
}

enum GradientGeometry {
    Spread(GradientKind),
    Collapsed,
}

fn gradient_paint(gradient: &Gradient) -> Result<Option<Paint>, BridgeError> {
    let mut stops = gradient.stops.iter().map(gradient_stop);
    let first = stops.next().ok_or(BridgeError::GradientWithoutStops)??;
    let stops = GradientStops::new(first, stops.collect::<Result<_, _>>()?)?;
    let (extend, interpolation) = (extend(gradient.tile), interpolation(gradient.interpolation));
    Ok(match geometry(gradient.kind)? {
        GradientGeometry::Spread(kind) => Some(Paint::gradient(Arc::new(GradientSpec::new(
            kind,
            stops,
            extend,
            interpolation,
        )?))),
        GradientGeometry::Collapsed => {
            (stops.color_when_collapsed(extend, interpolation)?).map(Paint::solid)
        }
    })
}

fn gradient_stop(stop: &ColorStop) -> Result<GradientStop, DrawError> {
    Ok(GradientStop::new(
        UnitInterval::new(stop.position)?,
        working_color(stop.color)?,
    ))
}

fn spread(length: f64) -> Result<Option<PositiveScalar>, DrawError> {
    if FiniteScalar::new(length)? <= FiniteScalar::ZERO {
        return Ok(None);
    }
    PositiveScalar::new(length).map(Some)
}

fn geometry(kind: SceneKind) -> Result<GradientGeometry, DrawError> {
    Ok(match kind {
        SceneKind::Linear { from, to } => GradientGeometry::Spread(GradientKind::Linear {
            start: point(from)?,
            end: point(to)?,
        }),
        SceneKind::Radial { center, radius } => {
            let center = point(center)?;
            match spread(radius.get())? {
                Some(radius) => GradientGeometry::Spread(GradientKind::Radial { center, radius }),
                None => GradientGeometry::Collapsed,
            }
        }
        SceneKind::Sweep { center, start, end } => {
            let direction = if end < start {
                SweepDirection::Counterclockwise
            } else {
                SweepDirection::Clockwise
            };
            let (center, start_angle) = (point(center)?, FiniteScalar::new(start.to_radians())?);
            match spread((end - start).abs().to_radians())? {
                Some(span) => GradientGeometry::Spread(GradientKind::Sweep {
                    center,
                    start_angle,
                    span,
                    direction,
                }),
                None => GradientGeometry::Collapsed,
            }
        }
        SceneKind::Conical {
            start,
            start_radius,
            end,
            end_radius,
        } => GradientGeometry::Spread(GradientKind::TwoPointConical {
            start_center: point(start)?,
            start_radius: NonNegativeScalar::new(start_radius.get())?,
            end_center: point(end)?,
            end_radius: NonNegativeScalar::new(end_radius.get())?,
        }),
    })
}

const fn extend(tile: TileMode) -> GradientExtend {
    match tile {
        TileMode::Clamp => GradientExtend::Clamp,
        TileMode::Repeat => GradientExtend::Repeat,
        TileMode::Mirror => GradientExtend::Mirror,
        TileMode::Decal => GradientExtend::Decal,
    }
}

const fn interpolation(interpolation: ColorInterpolation) -> InterpolationSpace {
    match interpolation {
        ColorInterpolation::Oklab => InterpolationSpace::Oklab,
        ColorInterpolation::Oklch(path) => InterpolationSpace::Oklch(hue_path(path)),
        ColorInterpolation::LinearRgb => InterpolationSpace::LinearRec2020,
        ColorInterpolation::Srgb => InterpolationSpace::Srgb,
    }
}

const fn hue_path(path: SceneHuePath) -> HuePath {
    match path {
        SceneHuePath::Shorter => HuePath::Shorter,
        SceneHuePath::Longer => HuePath::Longer,
        SceneHuePath::Increasing => HuePath::Increasing,
        SceneHuePath::Decreasing => HuePath::Decreasing,
    }
}
