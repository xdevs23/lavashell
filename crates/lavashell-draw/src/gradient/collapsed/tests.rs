// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::{InterpolationSpace, LinearRec2020, WorkingColor, WorkingPixel};
use crate::geometry::VectorPoint;
use crate::gradient::{GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops};
use crate::scalar::UnitInterval;

const MIDPOINT_SAMPLES: u32 = 100_000;

fn color(r: f64, g: f64, b: f64, alpha: f64) -> Result<WorkingColor, DrawError> {
    Ok(WorkingColor::new(
        LinearRec2020::new(r, g, b)?,
        UnitInterval::new(alpha)?,
    ))
}

fn stop((position, color): (f64, WorkingColor)) -> Result<GradientStop, DrawError> {
    Ok(GradientStop::new(UnitInterval::new(position)?, color))
}

fn stops(
    first: (f64, WorkingColor),
    rest: &[(f64, WorkingColor)],
) -> Result<GradientStops, DrawError> {
    let rest = rest.iter().copied().map(stop);
    GradientStops::new(stop(first)?, rest.collect::<Result<_, _>>()?)
}

fn largest_difference(a: WorkingPixel, b: WorkingPixel) -> f64 {
    (a.channels().into_iter())
        .zip(b.channels())
        .fold(0.0_f64, |largest, (a, b)| largest.max((a - b).abs()))
}

fn midpoint_mean(
    stops: &GradientStops,
    interpolation: InterpolationSpace,
    samples: u32,
) -> Result<WorkingPixel, DrawError> {
    let kind = GradientKind::Linear {
        start: VectorPoint::new(0.0, 0.0)?,
        end: VectorPoint::new(1.0, 0.0)?,
    };
    let spec = GradientSpec::new(kind, stops.clone(), GradientExtend::Clamp, interpolation)?;
    let width = 1.0 / f64::from(samples);
    Ok((0..samples)
        .map(|sample| spec.evaluate_at((f64::from(sample) + 0.5) * width, 0.0))
        .fold(WorkingPixel::TRANSPARENT, |sum, pixel| sum + pixel * width))
}

#[test]
fn a_collapsed_clamped_gradient_is_its_last_stop_and_a_collapsed_decal_draws_nothing()
-> Result<(), DrawError> {
    let (red, blue) = (color(1.0, 0.0, 0.0, 1.0)?, color(0.0, 0.0, 1.0, 0.5)?);
    let gradient = stops((0.2, red), &[(0.6, blue)])?;
    let interpolation = InterpolationSpace::Oklab;
    assert_eq!(
        gradient.color_when_collapsed(GradientExtend::Clamp, interpolation)?,
        Some(blue)
    );
    assert_eq!(
        gradient.color_when_collapsed(GradientExtend::Decal, interpolation)?,
        None
    );
    Ok(())
}

#[test]
fn a_collapsed_repeating_or_mirrored_gradient_is_the_mean_of_one_period_in_working_colour()
-> Result<(), DrawError> {
    let (red, blue) = (color(1.0, 0.0, 0.0, 1.0)?, color(0.0, 0.0, 1.0, 0.5)?);
    let gradient = stops((0.2, red), &[(0.6, blue)])?;
    let expected = red.to_premultiplied() * 0.4 + blue.to_premultiplied() * 0.6;
    for extend in [GradientExtend::Repeat, GradientExtend::Mirror] {
        let collapsed = gradient.color_when_collapsed(extend, InterpolationSpace::LinearRec2020)?;
        let off = collapsed.map(|color| largest_difference(color.to_premultiplied(), expected));
        assert!(
            off.is_some_and(|off| off < 1e-12),
            "{extend:?}: {collapsed:?}"
        );
    }
    Ok(())
}

#[test]
fn the_mean_of_a_collapsed_period_follows_the_interpolation_of_each_space_within_f32_precision()
-> Result<(), DrawError> {
    let gradient = stops(
        (0.1, color(0.9, 0.1, 0.0, 1.0)?),
        &[
            (0.5, color(0.0, 0.3, 0.8, 0.25)?),
            (0.5, color(0.2, 0.9, 0.1, 1.0)?),
            (0.85, color(0.6, 0.6, 0.6, 0.0)?),
        ],
    )?;
    for interpolation in InterpolationSpace::ALL {
        let collapsed = gradient.color_when_collapsed(GradientExtend::Repeat, interpolation)?;
        let coarse = midpoint_mean(&gradient, interpolation, MIDPOINT_SAMPLES)?;
        let sampled = midpoint_mean(&gradient, interpolation, 2 * MIDPOINT_SAMPLES)?;
        let error_left_by_the_quartering_midpoint_rule = largest_difference(coarse, sampled) / 3.0;
        let off = collapsed.map(|color| largest_difference(color.to_premultiplied(), sampled));
        assert!(
            off.is_some_and(|off| {
                off <= f64::from(f32::EPSILON) + error_left_by_the_quartering_midpoint_rule
            }),
            "{interpolation:?}: {collapsed:?} against {sampled:?}"
        );
    }
    Ok(())
}
