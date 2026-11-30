// SPDX-License-Identifier: GPL-3.0-only
use super::{CARD, LIGHT, Screen, assert_near, fill, group, leaf, premultiplied, rect, tree};
use crate::failure::DrawFailure;
use crate::test_error::TestError;
use lavashell_core::color::ColorInterpolation;
use lavashell_core::gradient::{ColorStop, Gradient, GradientKind, TileMode};
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::GroupValues;
use lavashell_core::shape::{Corners, Radius};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(4);

fn springing<T: Animatable>(from: T, to: T) -> Result<Vec<T>, TestError> {
    let motion = Motion::default();
    let animation = motion.animation(from)?;
    animation.animate_to(to, Spring::new(Duration::from_millis(400), 0.3)?)?;
    let mut sampled = Vec::new();
    let mut now = Duration::ZERO;
    while animation.is_running() {
        motion.advance(now);
        sampled.push(animation.get());
        now += FRAME;
    }
    Ok(sampled)
}

#[test]
fn a_group_whose_opacity_is_no_number_is_left_out_as_a_number_out_of_range() -> Result<(), TestError>
{
    let scene = tree([
        leaf(1, None, vec![fill(rect(2.0, 2.0, 10.0, 10.0), LIGHT)])?,
        group(
            2,
            GroupValues {
                opacity: f64::NAN,
                ..GroupValues::default()
            },
        ),
        leaf(3, Some(2), vec![fill(rect(20.0, 2.0, 10.0, 10.0), CARD)])?,
    ])?;
    let mut screen = Screen::unscaled()?;
    screen.paint_all(&scene)?;
    assert_near(screen.pixel(5, 5), premultiplied(LIGHT, 1.0)?);
    assert_eq!(screen.pixel(25, 5).alpha(), 0.0);
    let refused = screen.painter.take_draw_failures();
    assert_eq!(refused.count(DrawFailure::NumberRange), 1);
    assert_eq!(refused.total(), 1);
    Ok(())
}

#[test]
fn a_clip_whose_animated_corner_radius_undershoots_zero_clips_with_sharp_corners()
-> Result<(), TestError> {
    let clip = |radius: Dp| DrawCommand::Clip {
        rect: rect(4.0, 4.0, 20.0, 16.0),
        corners: Corners::all(Radius::circular(radius)),
    };
    let radii = springing(8.dp(), 0.2.dp())?;
    assert!(radii.iter().any(|radius| *radius <= -1.dp()));
    for radius in radii {
        let commands = vec![
            DrawCommand::Save,
            clip(radius),
            fill(rect(0.0, 0.0, 40.0, 30.0), CARD),
            DrawCommand::Restore,
        ];
        let mut screen = Screen::unscaled()?;
        screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
        assert_eq!(screen.painter.take_draw_failures().total(), 0, "{radius:?}");
        assert_near(screen.pixel(12, 12), premultiplied(CARD, 1.0)?);
        assert_eq!(screen.pixel(2, 2).alpha(), 0.0);
        if radius <= Dp::ZERO {
            assert_near(screen.pixel(4, 4), premultiplied(CARD, 1.0)?);
        }
    }
    Ok(())
}

#[test]
fn a_group_whose_animated_scale_collapses_draws_nothing_beside_a_retained_leaf()
-> Result<(), TestError> {
    let shadowed = DrawCommand::Shadow {
        shape: rect(20.0, 2.0, 10.0, 10.0).into(),
        shadow: Shadow::new(CARD, 2.dp(), Point::new(1.dp(), 1.dp()))?,
    };
    let scene = |scale: f64| {
        tree([
            leaf(1, None, vec![fill(rect(2.0, 2.0, 10.0, 10.0), LIGHT)])?,
            group(
                2,
                GroupValues {
                    transform: Affine::scale(scale, scale),
                    ..GroupValues::default()
                },
            ),
            leaf(
                3,
                Some(2),
                vec![
                    shadowed.clone(),
                    DrawCommand::Save,
                    DrawCommand::Transform(Affine::scale(0.0, 1.0)),
                    shadowed.clone(),
                    DrawCommand::Restore,
                ],
            )?,
        ])
    };
    let mut screen = Screen::unscaled()?;
    screen.paint_all(&scene(1.0)?)?;
    screen.paint_all(&scene(0.0)?)?;
    assert_near(screen.pixel(5, 5), premultiplied(LIGHT, 1.0)?);
    assert_eq!(screen.pixel(25, 7).alpha(), 0.0);
    assert_eq!(screen.painter.take_draw_failures().total(), 0);
    Ok(())
}

#[test]
fn a_collapsed_transform_skips_its_nested_scopes_unrecorded_and_draws_on_after_its_restore()
-> Result<(), TestError> {
    let stopless = Brush::Gradient(Gradient::new(
        GradientKind::Linear {
            from: Point::new(0.dp(), 0.dp()),
            to: Point::new(8.dp(), 0.dp()),
        },
        Vec::new(),
    ));
    let unfillable = DrawCommand::Fill {
        shape: rect(0.0, 0.0, 40.0, 30.0).into(),
        brush: stopless,
    };
    let commands = vec![
        DrawCommand::Save,
        DrawCommand::Transform(Affine::scale(0.0, 1.0)),
        unfillable.clone(),
        DrawCommand::Opacity(0.5),
        unfillable.clone(),
        DrawCommand::Restore,
        DrawCommand::Clip {
            rect: rect(0.0, 0.0, 40.0, 30.0),
            corners: Corners::all(Radius::circular(Dp::new(f64::NAN))),
        },
        unfillable,
        DrawCommand::Restore,
        fill(rect(2.0, 2.0, 10.0, 10.0), LIGHT),
    ];
    let mut screen = Screen::unscaled()?;
    screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
    assert_eq!(screen.painter.take_draw_failures().total(), 0);
    assert_near(screen.pixel(5, 5), premultiplied(LIGHT, 1.0)?);
    assert_eq!(screen.pixel(25, 20).alpha(), 0.0);
    Ok(())
}

#[test]
fn a_shadow_and_a_backdrop_whose_animated_blur_undershoots_zero_draw_unblurred()
-> Result<(), TestError> {
    let blurred = |blur: Dp| -> Result<Material, TestError> {
        Ok(Material::new(Color::TRANSPARENT)
            .backdrop(Backdrop::blur(blur)?)
            .shadow(Shadow::new(CARD, blur, Point::new(0.dp(), 0.dp()))?))
    };
    let materials = springing(blurred(6.dp())?, blurred(0.2.dp())?)?;
    let blurs = |material: &Material| {
        (material.shadows.first().map(|shadow| shadow.blur.get()))
            .zip(material.backdrop.map(|backdrop| backdrop.blur.get()))
    };
    assert!(
        materials
            .iter()
            .any(|material| blurs(material) == Some((Dp::ZERO, Dp::ZERO)))
    );
    for material in &materials {
        let (Some(shadow), Some(effect)) = (material.shadows.first(), material.backdrop) else {
            return Err(TestError::Missing(
                "the shadow and the backdrop of the material",
            ));
        };
        let card = rect(10.0, 8.0, 16.0, 12.0);
        let commands = vec![
            fill(rect(0.0, 0.0, 40.0, 30.0), LIGHT),
            DrawCommand::Shadow {
                shape: card.into(),
                shadow: *shadow,
            },
            DrawCommand::Backdrop {
                shape: card.into(),
                effect,
            },
        ];
        let mut screen = Screen::unscaled()?;
        screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
        assert_eq!(screen.painter.take_draw_failures().total(), 0, "{shadow:?}");
        if blurs(material) == Some((Dp::ZERO, Dp::ZERO)) {
            assert_near(screen.pixel(9, 13), premultiplied(LIGHT, 1.0)?);
            assert_near(screen.pixel(10, 13), screen.pixel(17, 13));
            assert_near(screen.pixel(10, 8), screen.pixel(17, 13));
        }
    }
    Ok(())
}

#[test]
fn a_gradient_whose_animated_inner_stops_overshoot_past_each_other_draws_every_frame()
-> Result<(), TestError> {
    let linear = |inner: [f64; 2]| {
        let kind = GradientKind::Linear {
            from: Point::new(0.dp(), 0.dp()),
            to: Point::new(40.dp(), 0.dp()),
        };
        let stops = [
            ColorStop::new(0.0, CARD),
            ColorStop::new(inner[0], LIGHT),
            ColorStop::new(inner[1], CARD),
            ColorStop::new(1.0, LIGHT),
        ];
        Material::new(Gradient::new(kind, stops))
    };
    for material in springing(linear([0.1, 0.9]), linear([0.5, 0.5]))? {
        let commands = vec![DrawCommand::Fill {
            shape: rect(0.0, 0.0, 40.0, 30.0).into(),
            brush: material.fill.clone(),
        }];
        let mut screen = Screen::unscaled()?;
        screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
        assert_eq!(
            screen.painter.take_draw_failures().total(),
            0,
            "{:?}",
            material.fill
        );
    }
    Ok(())
}

const BELOW: Color = Color::rgb(0x0030_6040);

fn collapsing_radial(tile: TileMode) -> Result<Brush, TestError> {
    let radial = |radius: Dp| {
        let kind = GradientKind::Radial {
            center: Point::new(20.dp(), 15.dp()),
            radius,
        };
        let stops = [ColorStop::new(0.0, CARD), ColorStop::new(1.0, LIGHT)];
        Material::new(Gradient {
            tile,
            interpolation: ColorInterpolation::LinearRgb,
            ..Gradient::new(kind, stops)
        })
    };
    let collapsed = |material: Material| {
        let radius = match &material.fill {
            Brush::Gradient(gradient) => match gradient.kind {
                GradientKind::Radial { radius, .. } => Some(radius),
                _ => None,
            },
            Brush::Solid(_) => None,
        };
        (radius == Some(Dp::ZERO)).then_some(material.fill)
    };
    (springing(radial(20.dp()), radial(0.3.dp()))?.into_iter())
        .find_map(collapsed)
        .ok_or(TestError::Missing(
            "a frame where the animated radius reaches zero",
        ))
}

fn painted_over_below(brush: Option<Brush>) -> Result<Screen, TestError> {
    let mut commands = vec![fill(rect(0.0, 0.0, 40.0, 30.0), BELOW)];
    commands.extend(brush.map(|brush| DrawCommand::Fill {
        shape: rect(4.0, 4.0, 32.0, 22.0).into(),
        brush,
    }));
    let mut screen = Screen::unscaled()?;
    screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
    Ok(screen)
}

#[test]
fn a_clamped_radial_gradient_whose_animated_radius_collapses_fills_with_its_last_stop()
-> Result<(), TestError> {
    let collapsed = painted_over_below(Some(collapsing_radial(TileMode::Clamp)?))?;
    let last_stop = painted_over_below(Some(LIGHT.into()))?;
    assert_eq!(collapsed.painter.take_draw_failures().total(), 0);
    assert_eq!(collapsed.pixels(), last_stop.pixels());
    Ok(())
}

#[test]
fn a_decal_radial_gradient_whose_animated_radius_collapses_draws_nothing() -> Result<(), TestError>
{
    let collapsed = painted_over_below(Some(collapsing_radial(TileMode::Decal)?))?;
    let below = painted_over_below(None)?;
    assert_eq!(collapsed.painter.take_draw_failures().total(), 0);
    assert_eq!(collapsed.plan.ops().len(), below.plan.ops().len());
    assert_eq!(collapsed.pixels(), below.pixels());
    Ok(())
}

#[test]
fn a_repeating_or_mirrored_radial_gradient_whose_animated_radius_collapses_fills_with_its_mean()
-> Result<(), TestError> {
    let mean = premultiplied(CARD, 0.5)? + premultiplied(LIGHT, 0.5)?;
    for tile in [TileMode::Repeat, TileMode::Mirror] {
        let collapsed = painted_over_below(Some(collapsing_radial(tile)?))?;
        assert_eq!(
            collapsed.painter.take_draw_failures().total(),
            0,
            "{tile:?}"
        );
        assert_near(collapsed.pixel(20, 15), mean);
        assert_near(collapsed.pixel(2, 2), premultiplied(BELOW, 1.0)?);
    }
    Ok(())
}

#[test]
fn a_sweep_gradient_whose_span_closes_fills_with_its_last_stop() -> Result<(), TestError> {
    let kind = GradientKind::Sweep {
        center: Point::new(20.dp(), 15.dp()),
        start: 90.0,
        end: 90.0,
    };
    let stops = [ColorStop::new(0.0, CARD), ColorStop::new(1.0, LIGHT)];
    let collapsed = painted_over_below(Some(Gradient::new(kind, stops).into()))?;
    let last_stop = painted_over_below(Some(LIGHT.into()))?;
    assert_eq!(collapsed.painter.take_draw_failures().total(), 0);
    assert_eq!(collapsed.pixels(), last_stop.pixels());
    Ok(())
}

#[test]
fn a_radial_gradient_whose_radius_is_no_number_is_left_out_as_a_number_out_of_range()
-> Result<(), TestError> {
    let kind = GradientKind::Radial {
        center: Point::new(20.dp(), 15.dp()),
        radius: Dp::new(f64::NAN),
    };
    let stops = [ColorStop::new(0.0, CARD), ColorStop::new(1.0, LIGHT)];
    let refused = painted_over_below(Some(Gradient::new(kind, stops).into()))?;
    let below = painted_over_below(None)?;
    let failures = refused.painter.take_draw_failures();
    assert_eq!(failures.count(DrawFailure::NumberRange), 1);
    assert_eq!(failures.total(), 1);
    assert_eq!(refused.pixels(), below.pixels());
    Ok(())
}

#[test]
fn an_opacity_command_draws_like_a_group_with_the_same_opacity() -> Result<(), TestError> {
    for opacity in [1.2, 0.4, -0.3] {
        let card = fill(rect(4.0, 4.0, 20.0, 16.0), CARD);
        let as_command = vec![
            DrawCommand::Save,
            DrawCommand::Opacity(opacity),
            card.clone(),
            DrawCommand::Restore,
        ];
        let mut commanded = Screen::unscaled()?;
        commanded.paint_all(&tree([leaf(1, None, as_command)?])?)?;
        let values = GroupValues {
            opacity,
            ..GroupValues::default()
        };
        let mut grouped = Screen::unscaled()?;
        grouped.paint_all(&tree([group(1, values), leaf(2, Some(1), vec![card])?])?)?;
        assert_eq!(
            commanded.painter.take_draw_failures().total(),
            0,
            "{opacity}"
        );
        assert_eq!(grouped.painter.take_draw_failures().total(), 0, "{opacity}");
        assert!(commanded.pixels() == grouped.pixels(), "{opacity}");
    }
    Ok(())
}
