// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, premultiplied};
use crate::test_error::TestError;
use crate::test_shapes::union;
use lavashell_core::prelude::*;
use lavashell_draw::{FLATTENING_TOLERANCE_PX, WorkingPixel};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 48;
const MIDDLE_ROW: u32 = HEIGHT / 2;
const RED: Color = Color::rgb(0x00ff_0000);

fn drawn(paint: impl Fn(&mut Drawing<'_>) + 'static) -> Result<Screen, TestError> {
    Screen::new(WIDTH, HEIGHT, Affine::IDENTITY)?.drawn(paint)
}

fn alpha(screen: &Screen, x: u32, y: u32) -> f64 {
    screen.pixel(x, y).alpha()
}

fn shows(pixel: WorkingPixel, expected: WorkingPixel) -> bool {
    (pixel.channels().into_iter())
        .zip(expected.channels())
        .all(|(seen, expected)| (seen - expected).abs() < 0.02)
}

fn red() -> Result<WorkingPixel, TestError> {
    premultiplied(RED, 1.0)
}

fn white() -> Result<WorkingPixel, TestError> {
    premultiplied(Color::WHITE, 1.0)
}

fn square() -> Result<Shape, TestError> {
    Ok(Shape::Contour(Polygon::new([
        Point::new(20.dp(), 10.dp()),
        Point::new(50.dp(), 10.dp()),
        Point::new(50.dp(), 40.dp()),
        Point::new(20.dp(), 40.dp()),
    ])?))
}

fn rounded(rect: Rect, radius: Dp) -> UnionMember {
    RoundedRect::new(rect, Corners::all(radius)).into()
}

fn pills(gap: f64, spacing: f64) -> Result<Shape, TestError> {
    let pill = |x: f64| rounded(Rect::new(Dp::new(x), 14.dp(), 30.dp(), 20.dp()), 10.dp());
    let middle = f64::from(WIDTH) / 2.0;
    union(
        [pill(middle - gap / 2.0 - 30.0), pill(middle + gap / 2.0)],
        Dp::new(spacing),
    )
}

fn neck(screen: &Screen) -> f64 {
    alpha(screen, WIDTH / 2, MIDDLE_ROW)
}

fn spread_and_inset_shadows() -> Result<Material, TestError> {
    Ok(Material::new(Color::TRANSPARENT)
        .shadow(Shadow::new(RED, 0.dp(), Point::new(0.dp(), 0.dp()))?.spread(4.dp())?)
        .shadow(
            Shadow::new(Color::WHITE, 0.dp(), Point::new(0.dp(), 0.dp()))?
                .spread(3.dp())?
                .inset(true),
        ))
}

#[test]
fn four_radii_fill_round_only_their_own_corners() -> Result<(), TestError> {
    let shape = RoundedRect::new(
        Rect::new(8.dp(), 8.dp(), 80.dp(), 32.dp()),
        Corners::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
    );
    let screen = drawn(move |d| d.material(shape, &Material::new(Color::WHITE)))?;
    assert!(alpha(&screen, 9, 9) < 0.01);
    assert!(alpha(&screen, 86, 9) > 0.98);
    assert!(alpha(&screen, 86, 38) < 0.01);
    assert!(alpha(&screen, 9, 38) > 0.98);
    Ok(())
}

#[test]
fn pills_round_their_short_sides_into_half_circles() -> Result<(), TestError> {
    let pill = RoundedRect::new(
        Rect::new(8.dp(), 8.dp(), 80.dp(), 32.dp()),
        Corners::all(Dp::INFINITY),
    );
    let screen = drawn(move |d| d.fill(pill, Color::WHITE))?;
    assert!(alpha(&screen, 9, MIDDLE_ROW) > 0.98);
    assert!(alpha(&screen, 48, 9) > 0.98);
    assert!(alpha(&screen, 9, 9) < 0.01);
    assert!(alpha(&screen, 86, 38) < 0.01);
    Ok(())
}

#[test]
fn contour_borders_follow_their_placement() -> Result<(), TestError> {
    for (placement, inside, outside) in [
        (BorderPlacement::Inside, true, false),
        (BorderPlacement::Center, true, true),
        (BorderPlacement::Outside, false, true),
    ] {
        let material =
            Material::new(Color::WHITE).border(Stroke::new(RED, 4.dp())?.placement(placement));
        let contour = square()?;
        let screen = drawn(move |d| d.material(contour.clone(), &material))?;
        assert_eq!(shows(screen.pixel(21, 25), red()?), inside, "{placement:?}");
        assert_eq!(
            shows(screen.pixel(18, 25), red()?),
            outside,
            "{placement:?}"
        );
        assert!(!shows(screen.pixel(35, 25), red()?));
        assert!(alpha(&screen, 35, 25) > 0.98);
    }
    Ok(())
}

#[test]
fn contour_shadows_spread_and_inset_around_the_outline() -> Result<(), TestError> {
    let material = spread_and_inset_shadows()?;
    let contour = square()?;
    let screen = drawn(move |d| d.material(contour.clone(), &material))?;
    assert!(shows(screen.pixel(17, 25), red()?));
    assert!(alpha(&screen, 14, 25) < 0.01);
    assert!(shows(screen.pixel(21, 25), white()?));
    assert!(alpha(&screen, 35, 25) < 0.01);
    Ok(())
}

#[test]
fn unions_fill_every_member() -> Result<(), TestError> {
    let fused = union(
        [
            rounded(Rect::new(4.dp(), 4.dp(), 30.dp(), 40.dp()), 8.dp()),
            UnionMember::Contour(Polygon::new([
                Point::new(60.dp(), 10.dp()),
                Point::new(90.dp(), 10.dp()),
                Point::new(90.dp(), 40.dp()),
                Point::new(60.dp(), 40.dp()),
            ])?),
        ],
        0.dp(),
    )?;
    let screen = drawn(move |d| d.material(fused.clone(), &Material::new(Color::WHITE)))?;
    assert!(alpha(&screen, 18, MIDDLE_ROW) > 0.98);
    assert!(alpha(&screen, 75, MIDDLE_ROW) > 0.98);
    assert!(alpha(&screen, 50, MIDDLE_ROW) < 0.01);
    Ok(())
}

#[test]
fn unions_fuse_once_their_gap_reaches_the_spacing() -> Result<(), TestError> {
    for (gap, fused) in [(16.0, false), (10.0, true), (6.0, true), (0.0, true)] {
        let pair = pills(gap, 12.0)?;
        let screen = drawn(move |d| d.material(pair.clone(), &Material::new(Color::WHITE)))?;
        assert_eq!(neck(&screen) > 0.5, fused, "gap {gap}: {}", neck(&screen));
        assert!(alpha(&screen, 20, MIDDLE_ROW) > 0.98);
    }
    Ok(())
}

#[test]
fn fused_unions_keep_aligned_straight_edges_straight() -> Result<(), TestError> {
    let fused = union(
        [
            rounded(Rect::new(10.dp(), 14.dp(), 34.dp(), 20.dp()), 0.dp()),
            rounded(Rect::new(48.dp(), 14.dp(), 34.dp(), 20.dp()), 0.dp()),
        ],
        16.dp(),
    )?;
    let screen = drawn(move |d| d.material(fused.clone(), &Material::new(Color::WHITE)))?;
    assert!(alpha(&screen, 46, MIDDLE_ROW) > 0.98);
    assert!(alpha(&screen, 46, 12) < 0.01);
    assert!(alpha(&screen, 46, 35) < 0.01);
    Ok(())
}

#[test]
fn union_borders_and_shadows_follow_the_fused_outline() -> Result<(), TestError> {
    let fused = pills(4.0, 12.0)?;
    let material = Material::new(Color::TRANSPARENT).border(Stroke::new(RED, 3.dp())?);
    let bordered = fused.clone();
    let screen = drawn(move |d| d.material(bordered.clone(), &material))?;
    assert!(shows(screen.pixel(17, MIDDLE_ROW), red()?));
    assert!(alpha(&screen, 13, MIDDLE_ROW) < 0.01);
    assert!(neck(&screen) < 0.01, "the neck has no border inside");

    let material = spread_and_inset_shadows()?;
    let screen = drawn(move |d| d.material(fused.clone(), &material))?;
    assert!(shows(screen.pixel(14, MIDDLE_ROW), red()?));
    assert!(alpha(&screen, 10, MIDDLE_ROW) < 0.01);
    assert!(shows(screen.pixel(17, MIDDLE_ROW), white()?));
    assert!(neck(&screen) < 0.01, "the neck is deeper than the inset");
    Ok(())
}

#[test]
fn unions_with_contour_members_cover_each_member_and_leave_the_gaps() -> Result<(), TestError> {
    let fused = union(
        [
            rounded(Rect::new(4.dp(), 8.dp(), 26.dp(), 32.dp()), 8.dp()),
            UnionMember::Contour(Polygon::new([
                Point::new(36.dp(), 40.dp()),
                Point::new(48.dp(), 8.dp()),
                Point::new(60.dp(), 40.dp()),
            ])?),
            rounded(Rect::new(66.dp(), 8.dp(), 26.dp(), 32.dp()), 8.dp()),
        ],
        0.dp(),
    )?;
    let screen = drawn(move |d| d.material(fused.clone(), &Material::new(Color::WHITE)))?;
    for x in [17, 48, 79] {
        assert!(alpha(&screen, x, 30) > 0.98, "member at {x}");
    }
    for x in [33, 63] {
        assert!(alpha(&screen, x, 30) < 0.02, "gap at {x}");
    }
    Ok(())
}

fn card() -> RoundedRect {
    RoundedRect::new(
        Rect::new(8.3.dp(), 8.6.dp(), 80.dp(), 30.5.dp()),
        Corners::all(8.dp()),
    )
}

fn pill(rect: Rect) -> RoundedRect {
    RoundedRect::new(rect, Corners::all(Dp::INFINITY))
}

fn filled(shape: Shape) -> Result<Screen, TestError> {
    drawn(move |d| d.fill(shape.clone(), Color::WHITE))
}

#[test]
fn a_fill_covers_the_card_and_leaves_the_hole_untouched() -> Result<(), TestError> {
    let inside = pill(Rect::new(30.dp(), 14.dp(), 36.dp(), 20.dp()));
    let past_the_right_edge = pill(Rect::new(70.dp(), 14.dp(), 40.dp(), 20.dp()));
    let past_the_top_left_corner = pill(Rect::new(-20.dp(), -10.dp(), 50.dp(), 30.dp()));
    for (hole, in_the_hole, on_the_card) in [
        (inside, [(48, 24), (48, 24)], (15, 24)),
        (past_the_right_edge, [(80, 24), (92, 24)], (15, 24)),
        (past_the_top_left_corner, [(20, 12), (4, 4)], (60, 30)),
    ] {
        let screen = filled(card().minus(hole))?;
        for (x, y) in in_the_hole {
            assert!(alpha(&screen, x, y) < f64::EPSILON, "{hole:?} at {x}, {y}");
        }
        let (x, y) = on_the_card;
        assert!(alpha(&screen, x, y) > 0.99, "{hole:?} at {x}, {y}");
    }
    Ok(())
}

#[test]
fn a_hole_that_covers_the_card_leaves_nothing() -> Result<(), TestError> {
    let covering = RoundedRect::new(card().rect.outset(4.dp()), Corners::default());
    for hole in [card(), covering] {
        let screen = filled(card().minus(hole))?;
        assert!(
            screen
                .pixels()
                .iter()
                .all(|pixel| pixel.alpha() < f64::EPSILON),
            "{hole:?}"
        );
    }
    Ok(())
}

#[test]
fn a_hole_that_shares_edges_with_the_card_leaves_no_seam() -> Result<(), TestError> {
    let rect = card().rect;
    let hole = RoundedRect::new(
        Rect::new(48.dp(), rect.y, 60.dp(), rect.height),
        Corners::default(),
    );
    let screen = filled(card().minus(hole))?;
    for x in 49..87 {
        for y in 0..HEIGHT {
            assert!(alpha(&screen, x, y) < f64::EPSILON, "seam at {x}, {y}");
        }
    }
    Ok(())
}

#[test]
fn a_hole_beside_the_card_cuts_nothing() -> Result<(), TestError> {
    let plain = filled(card().into())?;
    let beside = pill(Rect::new(90.dp(), 14.dp(), 20.dp(), 20.dp()));
    let cut = filled(card().minus(beside))?;
    let worst = (plain.pixels().iter())
        .zip(cut.pixels())
        .map(|(plain, cut)| (plain.alpha() - cut.alpha()).abs())
        .fold(0.0, f64::max);
    let both_outlines_within_the_flattening_tolerance = 2.0 * FLATTENING_TOLERANCE_PX;
    assert!(
        worst <= both_outlines_within_the_flattening_tolerance,
        "{worst}"
    );
    Ok(())
}

#[test]
fn strokes_and_shadows_follow_the_outline_of_the_hole() -> Result<(), TestError> {
    let shape = card().minus(pill(Rect::new(30.dp(), 14.dp(), 36.dp(), 20.dp())));
    let stroke = Stroke::new(Color::WHITE, 2.dp())?.placement(BorderPlacement::Center);
    let outline = shape.clone();
    let stroked = drawn(move |d| d.stroke(outline.clone(), stroke.clone()))?;
    let shadow = Shadow::new(Color::WHITE, 0.dp(), Point::new(0.dp(), 0.dp()))?.spread(3.dp())?;
    let shadowed = drawn(move |d| d.shadow(shape.clone(), shadow))?;
    assert!(alpha(&stroked, 27, MIDDLE_ROW) < f64::EPSILON);
    assert!(alpha(&stroked, 30, MIDDLE_ROW) > 0.98);
    assert!(alpha(&stroked, 32, MIDDLE_ROW) < f64::EPSILON);
    assert!(alpha(&stroked, 48, MIDDLE_ROW) < f64::EPSILON);
    assert!(alpha(&stroked, 15, MIDDLE_ROW) < f64::EPSILON);
    assert!(alpha(&shadowed, 31, MIDDLE_ROW) > 0.98);
    assert!(alpha(&shadowed, 36, MIDDLE_ROW) < f64::EPSILON);
    assert!(
        alpha(&shadowed, 15, MIDDLE_ROW) < f64::EPSILON,
        "inside the shape"
    );
    Ok(())
}

#[test]
fn strokes_and_shadows_leave_out_a_hole_past_the_edge_of_the_card() -> Result<(), TestError> {
    let shape = card().minus(pill(Rect::new(-20.dp(), -10.dp(), 50.dp(), 30.dp())));
    let stroke = Stroke::new(Color::WHITE, 2.dp())?.placement(BorderPlacement::Center);
    let outline = shape.clone();
    let stroked = drawn(move |d| d.stroke(outline.clone(), stroke.clone()))?;
    let shadow = Shadow::new(Color::WHITE, 0.dp(), Point::new(0.dp(), 0.dp()))?.spread(3.dp())?;
    let shadowed = drawn(move |d| d.shadow(shape.clone(), shadow))?;
    assert!(alpha(&stroked, 20, 19) > 0.5, "the hole inside the card");
    assert!(
        alpha(&stroked, 0, 20) < f64::EPSILON,
        "the hole past the card"
    );
    assert!(
        alpha(&shadowed, 0, 22) < f64::EPSILON,
        "beside the hole past the card"
    );
    Ok(())
}

#[test]
fn a_union_keeps_the_hole_of_a_member_open() -> Result<(), TestError> {
    let hole = pill(Rect::new(30.dp(), 14.dp(), 36.dp(), 20.dp()));
    let Shape::Hollow(hollow) = card().minus(hole) else {
        return Err(TestError::Unexpected("a card with a hole"));
    };
    let bar = RoundedRect::new(
        Rect::new(90.dp(), 10.dp(), 5.dp(), 28.dp()),
        Corners::all(2.5.dp()),
    );
    let screen = filled(union([UnionMember::Hollow(hollow), bar.into()], 4.dp())?)?;
    assert!(
        alpha(&screen, 48, MIDDLE_ROW) < f64::EPSILON,
        "inside the hole"
    );
    assert!(alpha(&screen, 15, MIDDLE_ROW) > 0.99, "inside the card");
    assert!(alpha(&screen, 92, MIDDLE_ROW) > 0.99, "inside the bar");
    Ok(())
}

#[test]
fn a_union_scaled_inside_its_leaf_follows_its_outline_to_the_device_pixel() -> Result<(), TestError>
{
    let scale = 4.0;
    let pair = |scale: f64| {
        let pill = |x: f64| {
            rounded(
                Rect::new(
                    Dp::new(x * scale),
                    Dp::new(2.0 * scale),
                    Dp::new(9.0 * scale),
                    Dp::new(8.0 * scale),
                ),
                Dp::new(4.0 * scale),
            )
        };
        union([pill(2.0), pill(12.0)], Dp::new(3.0 * scale))
    };
    let (small, large) = (pair(1.0)?, pair(scale)?);
    let scaled = drawn(move |d| {
        d.save();
        d.transform(Affine::scale(scale, scale));
        d.fill(small.clone(), Color::WHITE);
        d.restore();
    })?;
    let drawn_large = drawn(move |d| d.fill(large.clone(), Color::WHITE))?;
    let worst = (scaled.pixels().iter())
        .zip(drawn_large.pixels())
        .map(|(scaled, large)| (scaled.alpha() - large.alpha()).abs())
        .fold(0.0, f64::max);
    let both_outlines_within_the_tolerance_across_a_pixel_diagonal =
        2.0 * FLATTENING_TOLERANCE_PX * std::f64::consts::SQRT_2;
    assert!(
        worst <= both_outlines_within_the_tolerance_across_a_pixel_diagonal,
        "{worst}"
    );
    Ok(())
}
