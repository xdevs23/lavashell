// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, assert_near, premultiplied, within_binary16_rounding};
use crate::test_error::TestError;
use crate::test_surfaces::{EFFECT_STRIPES, EFFECT_SURFACE};
use lavashell_core::prelude::*;
use lavashell_core::units::{NonNegative, NonNegativeDp};
use lavashell_draw::WorkingPixel;
use lavashell_draw_glass::register::register as register_glass;

const MIDDLE_ROW: u32 = 24;
const MIDDLE_COLUMN: u32 = 48;
const RED: Color = Color::rgb(0x00ff_0000);
const BLUE: Color = Color::rgb(0x0000_00ff);
const STRIPES_LEFT_BY_A_BLUR_OVER_FIVE_TIMES_THEIR_WIDTH: f64 = 0.025;
const SAMPLES_OF_A_DISPERSED_LENS_ROUNDED_TO_BINARY16: f64 = 0.02;
const RAMP_BENT_BY_A_SMOOTH_LENS: f64 = 0.018;

fn drawn(paint: impl Fn(&mut Drawing<'_>) + 'static) -> Result<Screen, TestError> {
    let size = EFFECT_SURFACE.pixel_size();
    let screen = Screen::registered(size.width, size.height, Affine::IDENTITY, |registered| {
        register_glass(registered);
        Ok(())
    })?;
    screen.drawn(paint)
}

fn stripes(d: &mut Drawing<'_>) {
    EFFECT_STRIPES.fill_stripes(d, [Color::WHITE, Color::rgb(0)]);
}

fn card() -> Rect {
    Rect::new(16.dp(), 4.dp(), 64.dp(), 40.dp())
}

fn glass(refraction: f64, dispersion: f64, rim: f64) -> Result<Glass, TestError> {
    Ok(Glass {
        refraction: NonNegativeDp::try_new(Dp::new(refraction))?,
        dispersion: NonNegativeDp::try_new(Dp::new(dispersion))?,
        rim: NonNegative::try_new(rim)?,
    })
}

fn red_channel(screen: &Screen, x: u32, y: u32) -> f64 {
    screen.pixel(x, y).channels()[0]
}

fn opaque(color: Color) -> Result<WorkingPixel, TestError> {
    premultiplied(color, 1.0)
}

fn in_linear_rec2020(color: Color) -> Result<WorkingPixel, TestError> {
    let [r, g, b] = color.to_linear(Gamut::Rec2020);
    let alpha = color.alpha();
    Ok(WorkingPixel::new([r * alpha, g * alpha, b * alpha, alpha])?)
}

fn fraction_of_width_at_the_middle_column() -> f64 {
    (f64::from(MIDDLE_COLUMN) + 0.5) / EFFECT_SURFACE.size().width.get()
}

fn across_the_surface(colors: &[Color]) -> Result<Gradient, TestError> {
    Ok(Gradient::linear(
        Point::new(0.dp(), 0.dp()),
        Point::new(EFFECT_SURFACE.size().width, 0.dp()),
        colors,
    )?)
}

#[test]
fn floating_point_paint_preserves_hdr_headroom_and_fractional_channels() -> Result<(), TestError> {
    let bright = Color::linear([2.0, 0.123_456, 0.5], 1.0, Gamut::Srgb);
    let screen = drawn(move |d| d.fill(EFFECT_SURFACE.bounds(), bright))?;
    assert_near(screen.pixel(40, MIDDLE_ROW), in_linear_rec2020(bright)?);
    Ok(())
}

#[test]
fn backdrop_blurs_content_in_linear_light_and_leaves_foreground_sharp() -> Result<(), TestError> {
    let blur = Backdrop::blur(Dp::new(5.0))?;
    let screen = drawn(move |d| {
        stripes(d);
        d.backdrop(card(), blur);
        d.fill(Rect::new(40.dp(), 20.dp(), 4.dp(), 4.dp()), RED);
    })?;
    let blurred = red_channel(&screen, 35, MIDDLE_ROW);
    assert!(
        (blurred - 0.5).abs() < STRIPES_LEFT_BY_A_BLUR_OVER_FIVE_TIMES_THEIR_WIDTH,
        "{blurred}"
    );
    assert_near(screen.pixel(41, 21), opaque(RED)?);
    assert_near(screen.pixel(2, MIDDLE_ROW), opaque(Color::WHITE)?);
    assert_near(screen.pixel(6, MIDDLE_ROW), opaque(Color::rgb(0))?);
    Ok(())
}

#[test]
fn glass_displaces_only_its_backdrop_and_respects_rounded_bounds() -> Result<(), TestError> {
    let through = |refraction: f64| -> Result<Screen, TestError> {
        let effect = Backdrop::glass(Dp::ZERO, glass(refraction, 0.0, 0.0)?)?;
        drawn(move |d| {
            stripes(d);
            d.backdrop(Shape::rounded(card(), 12.dp()), effect);
        })
    };
    let (plain, bent) = (through(0.0)?, through(9.0)?);
    let change = (red_channel(&plain, 20, MIDDLE_ROW) - red_channel(&bent, 20, MIDDLE_ROW)).abs();
    assert!(change > 0.25, "displacement changed {change}");
    assert_eq!(
        plain.pixel(17, 5),
        bent.pixel(17, 5),
        "outside the rounded corner"
    );
    Ok(())
}

#[test]
fn glass_dispersion_preserves_neutral_color_across_transparent_edges() -> Result<(), TestError> {
    let effect = Backdrop::glass(Dp::ZERO, glass(0.0, 4.0, 0.0)?)?;
    let Size { width, height } = EFFECT_SURFACE.size();
    let screen = drawn(move |d| {
        d.fill(Rect::new(0.dp(), 0.dp(), 20.dp(), height), Color::WHITE);
        d.fill(
            Rect::new(20.dp(), 0.dp(), width - 20.dp(), height),
            Color::WHITE.with_alpha(0.25),
        );
        d.backdrop(card(), effect);
    })?;
    let edge = screen.pixel(17, MIDDLE_ROW);
    let neutral = (edge.channels().into_iter())
        .all(|channel| (channel - 1.0).abs() < SAMPLES_OF_A_DISPERSED_LENS_ROUNDED_TO_BINARY16);
    assert!(neutral, "neutral edge gained a colour fringe: {edge:?}");
    Ok(())
}

#[test]
fn glass_refraction_is_continuous_across_corner_diagonals() -> Result<(), TestError> {
    let effect = Backdrop::glass(Dp::ZERO, glass(20.0, 0.7, 0.14)?)?;
    let Size { width, height } = EFFECT_SURFACE.size();
    for radius in [0.0, 12.0, 20.0] {
        for end in [Point::new(width, 0.dp()), Point::new(0.dp(), height)] {
            let ramp = Gradient::linear(
                Point::new(0.dp(), 0.dp()),
                end,
                &[
                    Color::linear([0.05; 3], 1.0, Gamut::Srgb),
                    Color::linear([0.95; 3], 1.0, Gamut::Srgb),
                ],
            )?
            .interpolation(ColorInterpolation::LinearRgb);
            let screen = drawn(move |d| {
                d.fill(EFFECT_SURFACE.bounds(), ramp.clone());
                d.backdrop(Shape::rounded(card(), Dp::new(radius)), effect);
            })?;
            let red = |x, y| red_channel(&screen, x, y);
            for y in 18..31 {
                for x in 26..70 {
                    for (before, after) in [
                        (red(x - 1, y), red(x + 1, y)),
                        (red(x, y - 1), red(x, y + 1)),
                    ] {
                        let curvature = (before - 2.0 * red(x, y) + after).abs();
                        assert!(
                            curvature < RAMP_BENT_BY_A_SMOOTH_LENS,
                            "lens seam at ({x}, {y}), radius {radius}, ramp {end:?}: {curvature}"
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn default_gradient_interpolation_matches_color_mix() -> Result<(), TestError> {
    let chromatic = Color::oklch(0.6, 0.1, 260.0);
    for from in [
        Color::oklch(0.6, 0.1, 150.0),
        Color::WHITE,
        Color::oklch(0.6, 0.000_003, 30.0),
    ] {
        let gradient = across_the_surface(&[from, chromatic])?;
        let screen = drawn(move |d| d.fill(EFFECT_SURFACE.bounds(), gradient.clone()))?;
        let mixed = from.mix(chromatic, fraction_of_width_at_the_middle_column());
        let (seen, expected) = (
            screen.pixel(MIDDLE_COLUMN, MIDDLE_ROW),
            in_linear_rec2020(mixed)?,
        );
        assert!(
            within_binary16_rounding(seen, expected),
            "{from:?}: {seen:?} != {expected:?}"
        );
    }
    Ok(())
}

#[test]
fn transparent_gradient_endpoint_does_not_introduce_a_colored_fringe() -> Result<(), TestError> {
    let gradient = across_the_surface(&[RED.with_alpha(0.0), BLUE])?;
    let screen = drawn(move |d| d.fill(EFFECT_SURFACE.bounds(), gradient.clone()))?;
    assert_near(
        screen.pixel(MIDDLE_COLUMN, MIDDLE_ROW),
        in_linear_rec2020(BLUE.with_alpha(fraction_of_width_at_the_middle_column()))?,
    );
    Ok(())
}

#[test]
fn gradient_paths_preserve_canvas_origin_and_alpha_ramp() -> Result<(), TestError> {
    let gradient = Gradient::linear(
        Point::new(0.dp(), 0.dp()),
        Point::new(0.dp(), 40.dp()),
        &[Color::WHITE, Color::WHITE.with_alpha(0.0)],
    )?;
    let screen = drawn(move |d| {
        d.bounds = Rect::new(12.dp(), 4.dp(), 40.dp(), 40.dp());
        d.path(
            &[
                Point::new(0.dp(), 0.dp()),
                Point::new(40.dp(), 0.dp()),
                Point::new(40.dp(), 40.dp()),
                Point::new(0.dp(), 40.dp()),
            ],
            true,
            gradient.clone(),
            None,
        );
    })?;
    let along = |y: u32| (f64::from(y) + 0.5 - 4.0) / 40.0;
    for y in [8, 39] {
        assert_near(
            screen.pixel(30, y),
            in_linear_rec2020(Color::WHITE.with_alpha(1.0 - along(y)))?,
        );
    }
    assert_eq!(screen.pixel(8, 8).alpha(), 0.0);
    Ok(())
}
