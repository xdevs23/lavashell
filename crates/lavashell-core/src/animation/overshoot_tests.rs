// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::brush::Brush;
use crate::effects::Material;
use crate::geometry::{Color, Point, Rect, Size};
use crate::gradient::{ColorStop, Gradient, GradientKind};
use crate::test_error::{Required, TestError, TestResult};
use crate::units::{Dp, DpExt};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(4);

fn springing<T: Animatable>(from: T, to: T) -> Result<Vec<T>, TestError> {
    let motion = Motion::default();
    let animation = motion.animation(from)?;
    animation.animate_to(to, Spring::new(Duration::from_millis(400), 0.3)?)?;
    let rest = motion.next_rest().required("the time the spring rests")?;
    let mut sampled = Vec::new();
    let mut now = Duration::ZERO;
    while now <= rest {
        motion.advance(now);
        sampled.push(animation.get());
        now += FRAME;
    }
    Ok(sampled)
}

#[test]
fn an_animated_extent_that_undershoots_zero_collapses_to_zero() -> TestResult {
    let rects = springing(
        Rect::new(1.dp(), 2.dp(), 30.dp(), 40.dp()),
        Rect::new(1.dp(), 2.dp(), 0.5.dp(), 0.5.dp()),
    )?;
    assert!(
        rects
            .iter()
            .all(|rect| rect.width >= Dp::ZERO && rect.height >= Dp::ZERO)
    );
    assert!(rects.iter().any(|rect| rect.width == Dp::ZERO));
    let sizes = springing(Size::new(30.dp(), 40.dp()), Size::new(0.5.dp(), 0.5.dp()))?;
    assert!(
        sizes
            .iter()
            .all(|size| size.width >= Dp::ZERO && size.height >= Dp::ZERO)
    );
    assert!(sizes.iter().any(|size| size.height == Dp::ZERO));
    Ok(())
}

#[test]
fn an_animated_offset_moves_on_both_sides_of_zero() -> TestResult {
    let points = springing(Point::new(30.dp(), 0.dp()), Point::new(0.5.dp(), 0.dp()))?;
    assert!(points.iter().any(|point| point.x < Dp::ZERO));
    Ok(())
}

fn gradient(middle: f64) -> Material {
    let stops = [
        ColorStop::new(0.0, Color::TRANSPARENT),
        ColorStop::new(middle, Color::WHITE),
        ColorStop::new(1.0, Color::TRANSPARENT),
    ];
    let kind = GradientKind::Linear {
        from: Point::new(0.dp(), 0.dp()),
        to: Point::new(10.dp(), 0.dp()),
    };
    Material::new(Gradient::new(kind, stops))
}

fn middle_stop(material: &Material) -> Option<f64> {
    match &material.fill {
        Brush::Gradient(gradient) => gradient.stops.get(1).map(|stop| stop.position),
        Brush::Solid(_) => None,
    }
}

#[test]
fn an_animated_gradient_stop_that_overshoots_its_range_stays_at_its_end() -> TestResult {
    let materials = springing(gradient(0.1), gradient(0.95))?;
    let middles = (materials.iter().map(middle_stop))
        .collect::<Option<Vec<_>>>()
        .required("the middle stop of each animated gradient")?;
    assert!(
        middles
            .iter()
            .all(|position| (0.0..=1.0).contains(position))
    );
    assert!(middles.contains(&1.0));
    let falling = springing(gradient(0.9), gradient(0.05))?;
    assert!((falling.iter().filter_map(middle_stop)).any(|position| position == 0.0));
    Ok(())
}
