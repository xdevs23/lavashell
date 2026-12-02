// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_font::{probe_style_at, static_test_faces, test_font};
use crate::test_surfaces::{grayscale_text, lcd_destination, text_rendering};
use crate::text::{Shaper, TextAntialiasing, TextDestination, TextRendering};
use lavashell_core::protected_text::PrivateText;
use lavashell_draw::{GlyphFaceId, GlyphPositioning, PrimitiveShape};
use std::collections::BTreeSet;

const TEXT: &str = "HH";
const WRAPPABLE: &str = "HH HH";
const ONE_GLYPH_PER_LINE: &str = "H\nO\nI";

fn text(rect: Rect, style: &TextStyle<Dp>) -> DrawCommand {
    text_reading(TEXT, rect, style)
}

fn text_reading(value: &str, rect: Rect, style: &TextStyle<Dp>) -> DrawCommand {
    DrawCommand::Text {
        text: value.to_owned(),
        rect,
        style: style.clone().into(),
    }
}

fn painted_pixels(screen: &Screen) -> impl Iterator<Item = (u32, u32)> + '_ {
    let extent = screen.target.extent();
    (0..extent.height())
        .flat_map(move |y| (0..extent.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| screen.pixel(x, y).alpha() > 0.0)
}

fn inside(area: Rect) -> impl Fn((u32, u32)) -> bool {
    move |(x, y)| {
        let [x, y] = [f64::from(x), f64::from(y)];
        x + 1.0 > area.x.get()
            && x < (area.x + area.width).get()
            && y + 1.0 > area.y.get()
            && y < (area.y + area.height).get()
    }
}

#[test]
fn a_text_paints_its_glyphs_in_its_colour_inside_the_box_it_measures() -> Result<(), TestError> {
    let fonts = test_font()?;
    let style = probe_style_at(Sp::new(32.0));
    let measured = Shaper::new(&fonts)?
        .surface(super::SURFACE)
        .measure(TEXT, &style, Dp::INFINITY);
    let placed = rect(4.0, 6.0, 70.0, measured.height.get());
    let mut screen = Screen::showing_text(&fonts, 80, 60)?;
    screen.paint_all(&tree([leaf(1, None, vec![text(placed, &style)])?])?)?;
    let measured_box = Rect {
        width: measured.width,
        ..placed
    };
    assert!(painted_pixels(&screen).all(inside(measured_box)));
    let fully_covered = premultiplied(style.color, 1.0)?;
    assert!((screen.pixels().iter()).any(|&pixel| within_binary16_rounding(pixel, fully_covered)));
    Ok(())
}

fn colour_fringed(pixel: &WorkingPixel) -> bool {
    let [red, green, blue, _alpha_has_no_colour] = pixel.channels();
    red.total_cmp(&green).is_ne() || green.total_cmp(&blue).is_ne()
}

#[test]
fn subpixel_text_shows_colour_fringes_only_where_the_destination_is_proven_opaque()
-> Result<(), TestError> {
    let fonts = test_font()?;
    let style = probe_style_at(Sp::new(20.0));
    let line = rect(2.0, 2.0, 70.0, 30.0);
    let faded = GroupValues {
        opacity: 0.5,
        ..GroupValues::default()
    };
    let at_the_root = tree([leaf(1, None, vec![text(line, &style)])?])?;
    let in_a_faded_group = tree([group(1, faded), leaf(2, Some(1), vec![text(line, &style)])?])?;
    let under_an_opacity = tree([leaf(
        1,
        None,
        vec![
            DrawCommand::Save,
            DrawCommand::Opacity(0.5),
            text(line, &style),
            DrawCommand::Restore,
        ],
    )?])?;
    let on_an_lcd = |scene: &SceneTree| -> Result<Screen, TestError> {
        let mut screen = Screen::showing_text(&fonts, 80, 40)?;
        (screen.painter).set_text_rendering(
            text_rendering(TextAntialiasing::Subpixel),
            lcd_destination(),
        );
        screen.paint_all(scene)?;
        Ok(screen)
    };
    assert!(on_an_lcd(&at_the_root)?.pixels().iter().any(colour_fringed));
    for faded in [in_a_faded_group, under_an_opacity] {
        assert!(!on_an_lcd(&faded)?.pixels().iter().any(colour_fringed));
    }
    Ok(())
}

#[test]
fn every_glyph_at_a_weight_between_two_static_faces_adds_the_coverage_of_both_by_their_shares()
-> Result<(), TestError> {
    let fonts = static_test_faces()?;
    let at = |weight: f64| -> Result<SceneTree, TestError> {
        let style = TextStyle {
            weight: FontWeight::try_new(weight)?,
            color: Color::WHITE,
            ..probe_style_at(Sp::new(24.0))
        };
        tree([leaf(
            1,
            None,
            vec![text_reading(
                ONE_GLYPH_PER_LINE,
                rect(2.0, 2.0, 76.0, 116.0),
                &style,
            )],
        )?])
    };
    let screen_width = 80;
    let painted = |scene: SceneTree| -> Result<Vec<WorkingPixel>, TestError> {
        let mut screen = Screen::showing_text(&fonts, screen_width, 120)?;
        screen.paint_all(&scene)?;
        Ok(screen.pixels().to_vec())
    };
    let (regular, bold, between) = (
        painted(at(400.0)?)?,
        painted(at(700.0)?)?,
        painted(at(550.0)?)?,
    );
    let halfway_between_the_faces = 0.5;
    let row_length = usize::try_from(screen_width)?;
    let mut rows_covered_by_both = BTreeSet::new();
    let pixels = regular.iter().zip(&bold).zip(&between).enumerate();
    for (index, ((regular, bold), between)) in pixels {
        let added = WorkingPixel::new([0, 1, 2, 3].map(|channel| {
            halfway_between_the_faces * (regular.channels()[channel] + bold.channels()[channel])
        }))?;
        let stored_three_times_in_binary16 = 3.0 * BINARY16_ROUNDING_BELOW_TWO;
        assert!(
            (between.channels().iter().zip(added.channels()))
                .all(|(between, added)| (between - added).abs() <= stored_three_times_in_binary16),
            "{between:?} != {added:?}"
        );
        if regular.alpha() >= 1.0 && bold.alpha() >= 1.0 {
            let _newly_covered_row = rows_covered_by_both.insert(index / row_length);
            assert!(between.alpha() >= 1.0, "{between:?}");
        }
    }
    let rows: Vec<usize> = rows_covered_by_both.into_iter().collect();
    let separate_bands = 1
        + (rows.windows(2))
            .filter(|pair| pair[1] > pair[0] + 1)
            .count();
    assert_eq!(separate_bands, ONE_GLYPH_PER_LINE.lines().count());
    Ok(())
}

#[test]
fn every_face_of_a_weight_between_two_static_faces_stays_inside_the_box_its_text_measures()
-> Result<(), TestError> {
    let fonts = static_test_faces()?;
    let closer_to_the_lighter_face = TextStyle {
        weight: FontWeight::try_new(450.0)?,
        ..probe_style_at(Sp::new(24.0))
    };
    let measured = Shaper::new(&fonts)?.surface(super::SURFACE).measure(
        WRAPPABLE,
        &closer_to_the_lighter_face,
        Dp::INFINITY,
    );
    let placed = rect(2.0, 2.0, measured.width.get(), measured.height.get());
    let mut screen = Screen::showing_text(&fonts, 120, 60)?;
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![text_reading(WRAPPABLE, placed, &closer_to_the_lighter_face)],
    )?])?)?;
    assert!(painted_pixels(&screen).count() > 0);
    assert!(painted_pixels(&screen).all(inside(placed)));
    Ok(())
}

#[test]
fn text_without_fractional_positioning_paints_alike_a_quarter_pixel_apart() -> Result<(), TestError>
{
    let fonts = test_font()?;
    let style = probe_style_at(Sp::new(20.0));
    let on_whole_pixels = |x: f64| -> Result<Screen, TestError> {
        let mut screen = Screen::showing_text(&fonts, 80, 40)?;
        let rendering = TextRendering {
            positioning: GlyphPositioning::WholePixel,
            ..grayscale_text().rendering
        };
        (screen.painter).set_text_rendering(rendering, TextDestination::default());
        let line = rect(x, 2.0, 70.0, 30.0);
        screen.paint_all(&tree([leaf(1, None, vec![text(line, &style)])?])?)?;
        Ok(screen)
    };
    assert_eq!(
        on_whole_pixels(4.0)?.pixels(),
        on_whole_pixels(4.25)?.pixels()
    );
    Ok(())
}

#[test]
fn private_text_paints_like_ordinary_text_of_its_value() -> Result<(), TestError> {
    let line = rect(2.0, 2.0, 76.0, 36.0);
    let at_weight = |weight: f64| -> Result<TextStyle<Dp>, TestError> {
        Ok(TextStyle {
            weight: FontWeight::try_new(weight)?,
            ..probe_style_at(Sp::new(24.0))
        })
    };
    for (fonts, style) in [
        (test_font()?, at_weight(400.0)?),
        (static_test_faces()?, at_weight(550.0)?),
    ] {
        let private = DrawCommand::PrivateText {
            text: PrivateText::of(TEXT, '*'),
            rect: line,
            style: style.clone().into(),
        };
        let painted = |command: DrawCommand| -> Result<Screen, TestError> {
            let mut screen = Screen::showing_text(&fonts, 80, 40)?;
            screen.paint_all(&tree([leaf(1, None, vec![command])?])?)?;
            Ok(screen)
        };
        assert_eq!(
            painted(private)?.pixels(),
            painted(text(line, &style))?.pixels()
        );
    }
    Ok(())
}

fn glyphs_drawn(plan: &ExecutionPlan) -> Vec<(GlyphFaceId, u32)> {
    (plan.ops().iter())
        .filter_map(|op| match op.shape() {
            PrimitiveShape::Glyphs(glyphs) => Some(glyphs),
            PrimitiveShape::RoundedRect(_)
            | PrimitiveShape::Band { .. }
            | PrimitiveShape::Path(_)
            | PrimitiveShape::Shadow { .. } => None,
        })
        .flat_map(|glyphs| glyphs.run().glyphs().iter())
        .map(|positioned| (positioned.glyph.face, positioned.glyph.glyph))
        .collect()
}

#[test]
fn a_colour_change_draws_the_glyphs_of_the_same_faces_again() -> Result<(), TestError> {
    let fonts = test_font()?;
    let line = rect(2.0, 2.0, 70.0, 30.0);
    let white = TextStyle {
        color: Color::WHITE,
        ..probe_style_at(Sp::new(20.0))
    };
    let red = TextStyle {
        color: Color::rgb(0x00ff_0000),
        ..white.clone()
    };
    let mut screen = Screen::showing_text(&fonts, 80, 40)?;
    screen.paint_all(&tree([leaf(1, None, vec![text(line, &white)])?])?)?;
    let in_white = glyphs_drawn(&screen.plan);
    screen.paint_all(&tree([leaf(1, None, vec![text(line, &red)])?])?)?;
    assert_ne!(in_white, []);
    assert_eq!(glyphs_drawn(&screen.plan), in_white);
    Ok(())
}

#[test]
fn a_partial_repaint_of_clipped_text_matches_a_full_repaint() -> Result<(), TestError> {
    let fonts = test_font()?;
    let style = probe_style_at(Sp::new(20.0));
    let scene = |x: f64| {
        tree([leaf(
            1,
            None,
            vec![
                DrawCommand::Save,
                DrawCommand::Clip {
                    rect: rect(4.0, 4.0, 50.0, 24.0),
                    corners: Corners::all(Dp::new(6.0)).into(),
                },
                text(rect(x, 2.0, 70.0, 30.0), &style),
                DrawCommand::Restore,
            ],
        )?])
    };
    let mut repainted = Screen::showing_text(&fonts, 80, 40)?;
    repainted.paint_all(&scene(2.0)?)?;
    repainted.paint(&scene(9.5)?, Some(rect(0.0, 0.0, 60.0, 34.0)))?;
    let mut fresh = Screen::showing_text(&fonts, 80, 40)?;
    fresh.paint_all(&scene(9.5)?)?;
    assert_eq!(repainted.pixels(), fresh.pixels());
    Ok(())
}

#[test]
fn a_text_policy_change_records_a_retained_text_leaf_again() -> Result<(), TestError> {
    let fonts = test_font()?;
    let style = probe_style_at(Sp::new(20.0));
    let scene = tree([leaf(
        1,
        None,
        vec![text(rect(2.0, 2.0, 70.0, 30.0), &style)],
    )?])?;
    let mut screen = Screen::showing_text(&fonts, 80, 40)?;
    screen.paint_all(&scene)?;
    screen.paint_all(&scene)?;
    let stats = screen.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (1, 1));
    (screen.painter).set_text_rendering(
        text_rendering(TextAntialiasing::Subpixel),
        lcd_destination(),
    );
    screen.paint_all(&scene)?;
    assert_eq!(screen.painter.render_stats().cache_misses, 2);
    let mut fresh = Screen::showing_text(&fonts, 80, 40)?;
    (fresh.painter).set_text_rendering(
        text_rendering(TextAntialiasing::Subpixel),
        lcd_destination(),
    );
    fresh.paint_all(&scene)?;
    assert_eq!(screen.pixels(), fresh.pixels());
    Ok(())
}
