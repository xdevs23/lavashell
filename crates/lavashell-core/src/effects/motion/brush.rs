// SPDX-License-Identifier: GPL-3.0-only

use super::{Interpolated, transparent};
use crate::animation::{
    Animatable, Fading, Trajectory, Vector, VectorSpace, composite_fields, entry,
};
use crate::brush::Brush;
use crate::color::ColorIn;
use crate::geometry::Color;
use crate::gradient::{ColorStop, Gradient, MOST_COORDINATES};
use crate::units::{Dp, NumberError};
use std::mem::discriminant;

composite_fields! {
    pub struct ColorStopParts {
        position: f64,
        color: ColorIn,
    }
}

type ColorStopVector = <ColorStopParts as Animatable>::Vector;

type Coordinates = Vector<MOST_COORDINATES>;

fn matching_stop(index: usize, count: usize, target_count: usize) -> usize {
    if count <= 1 || target_count <= 1 {
        return 0;
    }
    let target_steps = target_count - 1;
    (2 * index * (count - 1) + target_steps) / (2 * target_steps)
}

impl Interpolated<Brush> {
    fn stop(&self, position: f64, color: Color) -> ColorStopParts {
        ColorStopParts {
            position,
            color: self.in_space(color),
        }
    }

    fn geometry(&self) -> Result<Coordinates, NumberError> {
        match &self.value {
            Brush::Solid(_) => Ok(Coordinates::zero()),
            Brush::Gradient(gradient) => Vector::try_new(gradient.kind.coordinates()),
        }
    }

    fn stops(&self) -> Vec<ColorStopParts> {
        match &self.value {
            Brush::Solid(color) => vec![self.stop(0.0, *color)],
            Brush::Gradient(gradient) => (gradient.stops.iter())
                .map(|s| self.stop(s.position, s.color))
                .collect(),
        }
    }

    fn gradient(&self, gradient: &Gradient, stops: impl Iterator<Item = ColorStop>) -> Self {
        self.with_value(Brush::Gradient(Gradient {
            stops: stops.collect(),
            ..gradient.clone()
        }))
    }
}

impl Animatable for Interpolated<Brush> {
    type Vector = (Vec<ColorStopVector>, Coordinates);

    fn vector(&self) -> Result<Self::Vector, NumberError> {
        Ok((
            self.stops()
                .iter()
                .map(ColorStopParts::vector)
                .collect::<Result<_, _>>()?,
            self.geometry()?,
        ))
    }

    fn visible_step(pixel: Dp) -> f64 {
        ColorStopParts::visible_step(pixel)
            .min(Dp::visible_step(pixel))
            .min(f64::visible_step(pixel))
    }

    fn at(&self, (stop_vectors, geometry): Self::Vector) -> Self {
        match &self.value {
            Brush::Solid(color) => {
                let stop = self.stop(0.0, *color).at(entry(&stop_vectors, 0));
                self.with_value(Brush::Solid(stop.color.color))
            }
            Brush::Gradient(gradient) => {
                let stops = (self.stops().into_iter().enumerate())
                    .map(|(i, stop)| stop.at(entry(&stop_vectors, i)))
                    .scan(0.0, |reached: &mut f64, stop| {
                        let position = stop.position.clamp(*reached, 1.0);
                        *reached = position.max(*reached);
                        Some(ColorStop::new(position, stop.color.color))
                    });
                let kind = gradient.kind.with_coordinates(geometry.get());
                self.gradient(
                    &Gradient {
                        kind,
                        ..gradient.clone()
                    },
                    stops,
                )
            }
        }
    }

    fn retarget(
        &self,
        previous: &Self,
        current: Trajectory<Self::Vector>,
    ) -> Result<Trajectory<Self::Vector>, NumberError> {
        let (stops, before) = (self.stops(), previous.stops());
        let from_solid = matches!(previous.value, Brush::Solid(_));
        let each: Trajectory<Vec<ColorStopVector>> = (stops.iter().enumerate())
            .map(|(i, stop)| {
                let k = matching_stop(i, before.len(), stops.len());
                let Some(previous) = before.get(k) else {
                    return Ok(Trajectory::at_rest(stop.vector()?));
                };
                let mut trajectory = current.map(|(stop_vectors, _)| entry(stop_vectors, k));
                if from_solid {
                    let (position, _color_keeps_its_position) = &mut trajectory.position;
                    *position = stop.position.vector()?;
                    let (velocity, _color_keeps_its_velocity) = &mut trajectory.velocity;
                    *velocity = Vector::zero();
                }
                stop.retarget(previous, trajectory)
            })
            .collect::<Result<_, _>>()?;
        let end = self.geometry()?;
        let geometry = match (&self.value, &previous.value) {
            (Brush::Gradient(a), Brush::Gradient(b))
                if discriminant(&a.kind) == discriminant(&b.kind) =>
            {
                Trajectory {
                    end,
                    ..current.map(|(_, geometry)| *geometry)
                }
            }
            _ => Trajectory::at_rest(end),
        };
        Ok(Trajectory {
            position: (each.position, geometry.position),
            velocity: (each.velocity, geometry.velocity),
            end: (each.end, geometry.end),
        })
    }

    fn spanning(&self, previous: &Self) -> Self {
        match (&self.value, &previous.value) {
            (Brush::Solid(color), Brush::Gradient(other)) if !other.stops.is_empty() => {
                let stops = other
                    .stops
                    .iter()
                    .map(|s| ColorStop::new(s.position, *color));
                self.gradient(other, stops)
            }
            (Brush::Gradient(own), Brush::Gradient(other))
                if !own.stops.is_empty() && other.stops.len() > own.stops.len() =>
            {
                let (count, target_count) = (own.stops.len(), other.stops.len());
                let stops =
                    (0..target_count).map(|i| own.stops[matching_stop(i, count, target_count)]);
                self.gradient(own, stops)
            }
            _ => self.clone(),
        }
    }
}

impl Fading for Interpolated<Brush> {
    fn faded(&self) -> Self {
        match &self.value {
            Brush::Solid(color) => self.with_value(Brush::Solid(transparent(*color))),
            Brush::Gradient(gradient) => {
                let stops = (gradient.stops.iter())
                    .map(|stop| ColorStop::new(stop.position, transparent(stop.color)));
                self.gradient(gradient, stops)
            }
        }
    }
}
