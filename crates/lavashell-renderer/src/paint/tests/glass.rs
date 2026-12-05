// SPDX-License-Identifier: GPL-3.0-only
use super::{
    CARD, LIGHT, Screen, assert_near, drawn_commands, fill, leaf, premultiplied, rect, tree,
};
use crate::test_error::TestError;
use crate::test_scenes::{card_and_light_halves, pane};
use crate::test_shapes::{ellipse, union};
use crate::test_surfaces::EFFECT_STRIPES;
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::{GroupValues, Node};
use lavashell_core::shape::{Corners, RoundedRect as SceneRoundedRect};
use lavashell_core::units::{NonNegative, NonNegativeDp};
use lavashell_draw::WorkingPixel;
use lavashell_draw_glass::register::register as register_glass;
use lavashell_store::Store;
use lavashell_test_fixtures::insert;

pub(super) fn glass(refraction: f64) -> Result<Glass, TestError> {
    Ok(Glass {
        refraction: NonNegativeDp::try_new(Dp::new(refraction))?,
        dispersion: NonNegativeDp::ZERO,
        rim: NonNegative::try_new(0.0)?,
    })
}

fn painted_tree(register: impl FnOnce(&mut Store), tree: &SceneTree) -> Result<Screen, TestError> {
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register(registered);
        Ok(())
    })?;
    screen.paint_all(tree)?;
    Ok(screen)
}

pub(super) fn painted(
    register: impl FnOnce(&mut Store),
    effect: Backdrop,
) -> Result<Screen, TestError> {
    let mut commands = card_and_light_halves();
    commands.push(pane(effect));
    painted_tree(register, &tree([leaf(1, None, commands)?])?)
}

#[test]
fn glass_at_an_edge_shows_the_backdrop_from_further_inside() -> Result<(), TestError> {
    let screen = painted(register_glass, Backdrop::glass(Dp::ZERO, glass(20.0)?)?)?;
    assert_near(screen.pixel(35, 15), premultiplied(CARD, 1.0)?);
    assert_near(screen.pixel(4, 15), premultiplied(LIGHT, 1.0)?);
    assert_near(screen.pixel(38, 15), premultiplied(LIGHT, 1.0)?);
    Ok(())
}

#[test]
fn glass_that_bends_nothing_draws_what_its_blur_alone_draws() -> Result<(), TestError> {
    let through_glass = painted(register_glass, Backdrop::glass(Dp::new(2.0), glass(0.0)?)?)?;
    let blurred = painted(register_glass, Backdrop::blur(Dp::new(2.0))?)?;
    for (seen, blurred) in through_glass.pixels().iter().zip(blurred.pixels()) {
        assert_near(*seen, *blurred);
    }
    Ok(())
}

#[test]
fn glass_on_a_union_shows_the_backdrop_from_further_inside_each_member() -> Result<(), TestError> {
    let member =
        |x: f64| SceneRoundedRect::new(rect(x, 4.0, 14.0, 22.0), Corners::all(Dp::new(4.0)));
    let members = union([member(2.0).into(), member(24.0).into()], Dp::ZERO)?;
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_glass(registered);
        Ok(())
    })?;
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![
            fill(rect(0.0, 0.0, 12.0, 30.0), CARD),
            fill(rect(12.0, 0.0, 16.0, 30.0), LIGHT),
            fill(rect(28.0, 0.0, 12.0, 30.0), CARD),
            DrawCommand::Backdrop {
                shape: members,
                effect: Backdrop::glass(Dp::ZERO, glass(20.0)?)?,
            },
        ],
    )?])?)?;
    assert_near(screen.pixel(3, 15), premultiplied(LIGHT, 1.0)?);
    assert_near(screen.pixel(36, 15), premultiplied(LIGHT, 1.0)?);
    assert_near(screen.pixel(0, 15), premultiplied(CARD, 1.0)?);
    assert_near(screen.pixel(39, 15), premultiplied(CARD, 1.0)?);
    Ok(())
}

#[test]
fn glass_in_a_faded_group_bends_what_lies_below_the_group_and_fades_with_it()
-> Result<(), TestError> {
    let faded = GroupValues {
        opacity: 0.5,
        ..GroupValues::default()
    };
    let screen = painted_tree(
        register_glass,
        &tree([
            leaf(1, None, card_and_light_halves())?,
            insert(2, None, 1, Node::Group(faded.into())),
            leaf(
                3,
                Some(2),
                vec![pane(Backdrop::glass(Dp::ZERO, glass(20.0)?)?)],
            )?,
        ])?,
    )?;
    let (card, light) = (premultiplied(CARD, 1.0)?, premultiplied(LIGHT, 1.0)?);
    assert_near(screen.pixel(35, 15), light.lerp(card, 0.5));
    assert_near(screen.pixel(4, 15), card.lerp(light, 0.5));
    assert_near(screen.pixel(38, 15), light);
    Ok(())
}

#[test]
fn glass_on_a_transparent_surface_adds_white_light_at_its_rim_and_stays_transparent_facing_away()
-> Result<(), TestError> {
    let lit = Glass {
        rim: NonNegative::try_new(1.0)?,
        ..glass(6.0)?
    };
    let screen = painted_tree(
        register_glass,
        &tree([leaf(1, None, vec![pane(Backdrop::glass(Dp::ZERO, lit)?)])?])?,
    )?;
    let rim = screen.pixel(20, 4);
    let light = rim.channels()[3];
    assert!(light > 0.0, "{rim:?}");
    assert_near(rim, WorkingPixel::new([light; 4])?);
    for (x, y) in [(20, 15), (20, 25), (35, 15)] {
        assert_eq!(screen.pixel(x, y).channels(), [0.0; 4], "({x}, {y})");
    }
    Ok(())
}

const CHANGED_BY_REFRACTION: f64 = 0.01;

fn lensed_shapes() -> Result<Vec<Shape>, TestError> {
    let pill = |x: f64| {
        SceneRoundedRect::new(rect(x, 8.0, 40.0, 32.0), Corners::all(Dp::new(16.0))).into()
    };
    let card = SceneRoundedRect::new(rect(8.0, 6.0, 80.0, 36.0), Corners::all(Dp::new(10.0)));
    let hole = SceneRoundedRect::new(rect(30.0, 14.0, 20.0, 20.0), Corners::all(Dp::INFINITY));
    let triangle = UnionMember::Contour(Polygon::new([
        Point::new(Dp::new(50.0), Dp::new(40.0)),
        Point::new(Dp::new(70.0), Dp::new(8.0)),
        Point::new(Dp::new(90.0), Dp::new(40.0)),
    ])?);
    Ok(vec![
        SceneRoundedRect::new(
            rect(10.0, 6.0, 76.0, 36.0),
            Corners::new(Dp::new(18.0), Dp::ZERO, Dp::new(6.0), Dp::new(12.0)),
        )
        .into(),
        union([pill(6.0), pill(50.0)], Dp::new(12.0))?,
        ellipse(12, rect(12.0, 6.0, 72.0, 36.0))?,
        card.minus(hole),
        union([pill(6.0), triangle], Dp::new(4.0))?,
    ])
}

fn stripes_through_glass(
    shape: &Shape,
    refraction: f64,
    in_a_layer: bool,
) -> Result<Screen, TestError> {
    let effect = Backdrop::glass(Dp::ZERO, glass(refraction)?)?;
    let screen = Screen::registered(96, 48, Affine::IDENTITY, |registered| {
        register_glass(registered);
        Ok(())
    })?;
    let mut commands = drawn_commands(screen.size(), |d| {
        EFFECT_STRIPES.fill_stripes(d, [Color::WHITE, Color::rgb(0)]);
    })?;
    let backdrop = DrawCommand::Backdrop {
        shape: shape.clone(),
        effect,
    };
    if in_a_layer {
        commands.extend([DrawCommand::Opacity(0.5), backdrop, DrawCommand::Restore]);
    } else {
        commands.push(backdrop);
    }
    screen.showing(commands)
}

fn filled(shape: &Shape) -> Result<Screen, TestError> {
    let shape = shape.clone();
    Screen::registered(96, 48, Affine::IDENTITY, |_| Ok(()))?.drawn(move |d| {
        d.fill(shape.clone(), Color::WHITE);
    })
}

fn uncovered_with_its_neighbours(fill: &Screen, x: u32, y: u32) -> bool {
    let columns = x.saturating_sub(1)..=(x + 1).min(95);
    let rows = || y.saturating_sub(1)..=(y + 1).min(47);
    columns
        .into_iter()
        .all(|column| rows().all(|row| fill.pixel(column, row).channels()[3] == 0.0))
}

fn assert_refracts_only_inside(in_a_layer: bool) -> Result<(), TestError> {
    for shape in lensed_shapes()? {
        let plain = stripes_through_glass(&shape, 0.0, in_a_layer)?;
        let bent = stripes_through_glass(&shape, 9.0, in_a_layer)?;
        let coverage = filled(&shape)?;
        let mut refracted = 0;
        for y in 0..48 {
            for x in 0..96 {
                let change =
                    (plain.pixel(x, y).channels()[0] - bent.pixel(x, y).channels()[0]).abs();
                if uncovered_with_its_neighbours(&coverage, x, y) {
                    assert_eq!(plain.pixel(x, y), bent.pixel(x, y), "{shape:?} at {x}, {y}");
                } else if change > CHANGED_BY_REFRACTION {
                    refracted += 1;
                }
            }
        }
        assert!(refracted > 100, "{shape:?}: {refracted} refracted pixels");
    }
    Ok(())
}

#[test]
fn glass_refracts_inside_every_shape_and_nowhere_outside() -> Result<(), TestError> {
    assert_refracts_only_inside(false)
}

#[test]
fn glass_keeps_its_lens_in_layers() -> Result<(), TestError> {
    assert_refracts_only_inside(true)
}
