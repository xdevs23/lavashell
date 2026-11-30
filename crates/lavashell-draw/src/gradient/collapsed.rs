// SPDX-License-Identifier: GPL-3.0-only
use super::{GradientExtend, GradientStop, GradientStops};
use crate::DrawError;
use crate::color::{
    InterpolationSpace, LinearRec2020, WorkingColor, WorkingPixel, interpolate_colors,
};
use crate::scalar::UnitInterval;
use std::ops::Add;

impl GradientStops {
    pub fn color_when_collapsed(
        &self,
        extend: GradientExtend,
        interpolation: InterpolationSpace,
    ) -> Result<Option<WorkingColor>, DrawError> {
        match extend {
            GradientExtend::Clamp => Ok(Some(self.last().color)),
            GradientExtend::Decal => Ok(None),
            GradientExtend::Repeat | GradientExtend::Mirror => {
                straight_color(self.mean_over_one_period(interpolation)).map(Some)
            }
        }
    }

    fn last(&self) -> GradientStop {
        *self.rest.last().unwrap_or(&self.first)
    }

    fn mean_over_one_period(&self, interpolation: InterpolationSpace) -> WorkingPixel {
        let (first, last) = (self.first, self.last());
        let before = first.color.to_premultiplied() * first.position.get();
        let after = last.color.to_premultiplied() * (1.0 - last.position.get());
        (self.iter().zip(self.iter().skip(1)))
            .map(|(start, end)| {
                let width = end.position.get() - start.position.get();
                mean_between(start.color, end.color, interpolation) * width
            })
            .fold(before + after, Add::add)
    }
}

fn mean_between(
    start: WorkingColor,
    end: WorkingColor,
    interpolation: InterpolationSpace,
) -> WorkingPixel {
    let at = |fraction: f64| interpolate_colors(start, end, fraction, interpolation);
    let finest_distinct_fractions = 1_u32 << f32::MANTISSA_DIGITS;
    let mut intervals: u32 = 1;
    let mut trapezoid = (at(0.0) + at(1.0)) * 0.5;
    let mut simpson: Option<WorkingPixel> = None;
    while intervals < finest_distinct_fractions {
        let doubled = intervals * 2;
        let width = 1.0 / f64::from(doubled);
        let midpoints = (0..intervals)
            .map(|interval| at(f64::from(2 * interval + 1) * width))
            .fold(WorkingPixel::TRANSPARENT, Add::add);
        let refined = trapezoid * 0.5 + midpoints * width;
        let estimate = (refined * 4.0 + trapezoid * -1.0) * (1.0 / 3.0);
        if simpson.is_some_and(|previous| settles_in_f32(previous, estimate)) {
            return estimate;
        }
        (intervals, trapezoid, simpson) = (doubled, refined, Some(estimate));
    }
    simpson.unwrap_or(trapezoid)
}

fn settles_in_f32(previous: WorkingPixel, estimate: WorkingPixel) -> bool {
    (previous.channels().into_iter())
        .zip(estimate.channels())
        .all(|(previous, estimate)| {
            let step = f64::from(f32::EPSILON) * estimate.abs().max(1.0);
            (estimate - previous).abs() <= step || !estimate.is_finite()
        })
}

fn straight_color(mean: WorkingPixel) -> Result<WorkingColor, DrawError> {
    let [r, g, b] = mean.unpremultiplied();
    Ok(WorkingColor::new(
        LinearRec2020::new(r, g, b)?,
        UnitInterval::new(mean.alpha().clamp(0.0, 1.0))?,
    ))
}

#[cfg(test)]
mod tests;
