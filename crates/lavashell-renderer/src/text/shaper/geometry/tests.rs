// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use crate::test_font::{PROBE_FAMILY, probe_modifier, probe_style, test_font};
use crate::test_scenes::test_surface;
use crate::text::Shaper;
use lavashell_core::view::measure_size_that_fits;

fn probe_shaper() -> Result<Shaper, TestError> {
    Ok(Shaper::new(&test_font()?)?)
}

fn one_line() -> TextStyle<Dp> {
    TextStyle {
        max_lines: Some(1),
        ..probe_style()
    }
}

fn same_but_for_rounding_of_sums(one: Dp, other: Dp) -> bool {
    (one - other).abs() < 1e-9.dp()
}

fn left_edge(geometry: &TextGeometry, range: Range<usize>) -> Dp {
    (geometry.selection(range).iter())
        .map(|rect| rect.x)
        .fold(Dp::MAX, Dp::min)
}

fn right_edge(geometry: &TextGeometry, range: Range<usize>) -> Dp {
    (geometry.selection(range).iter())
        .map(|rect| rect.x + rect.width)
        .fold(Dp::ZERO, Dp::max)
}

#[test]
fn text_sized_beyond_the_finite_range_measures_as_empty() -> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let style = TextStyle::new(PROBE_FAMILY, Sp::new(f64::MAX), Color::WHITE).resolve_unscaled();
    assert_eq!(
        measurer.measure("Display", &style, Dp::INFINITY),
        Size::ZERO
    );
    assert_eq!(measurer.min_width("Display", &style), Dp::ZERO);
    assert!(
        measurer
            .geometry("Display", &style, 100.dp())
            .carets
            .is_empty()
    );
    Ok(())
}

#[test]
fn each_line_of_a_text_with_a_line_height_is_one_line_height_tall() -> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let subtitle = TextStyle::new(PROBE_FAMILY, 16.sp(), Color::WHITE).line_height(24.sp())?;
    let bold_first_word = TextStyle {
        spans: vec![TextSpan {
            range: 0..4,
            weight: Some(FontWeight::BOLD),
            italic: false,
            family: None,
            features: None,
        }],
        ..subtitle.clone()
    };
    let wrapping = "Open the companion app on your phone and keep Bluetooth turned on";
    for (scaling, style, expected_line) in [
        (1.0, subtitle.clone(), 24.dp()),
        (1.3, subtitle, 31.2.dp()),
        (1.0, bold_first_word, 24.dp()),
    ] {
        let scaling = TextScaling::linear(scaling).ok_or(TestError::Missing("scaling"))?;
        let style = style.resolve(&scaling);
        let line = measurer.line_height(&style);
        assert!(
            same_but_for_rounding_of_sums(line, expected_line),
            "{line:?}"
        );
        let row_top =
            |row: usize| -> Result<Dp, TestError> { Ok(line * f64::from(u32::try_from(row)?)) };
        for (text, width, least_rows) in [
            ("", 500.dp(), 1),
            ("Open\nthe\napp", 500.dp(), 3),
            ("Open\n\napp", 500.dp(), 3),
            ("Open\n", 500.dp(), 2),
            (wrapping, 120.dp(), 3),
        ] {
            let geometry = measurer.geometry(text, &style, width);
            for caret in &geometry.carets {
                assert!(
                    same_but_for_rounding_of_sums(caret.rect.y, row_top(caret.line)?),
                    "{text:?} {caret:?}"
                );
                assert_eq!(caret.rect.height, line, "{text:?} {caret:?}");
            }
            for cluster in &geometry.clusters {
                assert!(
                    same_but_for_rounding_of_sums(cluster.bounds.y, row_top(cluster.line)?),
                    "{text:?} {cluster:?}"
                );
                assert_eq!(cluster.bounds.height, line, "{text:?} {cluster:?}");
            }
            let rows = geometry.carets.last().map_or(0, |caret| caret.line + 1);
            assert!(rows >= least_rows, "{text:?}: {rows} rows");
            let height = measurer.measure(text, &style, width).height;
            assert!(
                same_but_for_rounding_of_sums(height, row_top(rows)?),
                "{text:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn wrapping_text_is_at_least_as_wide_as_its_longest_word() -> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    for max_lines in [Some(2), None] {
        let style = TextStyle {
            max_lines,
            ..probe_style()
        };
        let longest = measurer.measure("brightness", &style, Dp::INFINITY).width;
        assert!(longest > Dp::ZERO);
        assert_eq!(measurer.min_width("Display brightness", &style), longest);
    }
    Ok(())
}

#[test]
fn one_line_text_is_as_wide_as_its_ellipsis_or_itself_if_narrower() -> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let mut width = |text: &str| measurer.measure(text, &one_line(), Dp::INFINITY).width;
    let (ellipsis, word, dot) = (width("…"), width("Display"), width("."));
    assert!(Dp::ZERO < dot && dot < ellipsis && ellipsis < word);
    assert_eq!(
        measurer.min_width("Display brightness", &one_line()),
        ellipsis
    );
    assert_eq!(measurer.min_width(".", &one_line()), dot);
    assert_eq!(measurer.min_width("", &one_line()), Dp::ZERO);
    Ok(())
}

#[test]
fn a_probe_at_zero_width_measures_text_at_its_smallest_width() -> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let zero = Proposal {
        width: Some(0.dp()),
        height: None,
    };
    let mut wrapping = View::new(lavashell_test_fixtures::facts(), |ui| {
        ui.text("Display brightness", probe_modifier().max_lines(2));
    });
    let two_lines = TextStyle {
        max_lines: Some(2),
        ..probe_style()
    };
    let longest = measurer.measure("brightness", &two_lines, Dp::INFINITY);
    let probed = measure_size_that_fits(&mut wrapping, zero, &mut measurer)?;
    assert_eq!(probed.width, longest.width);
    assert!(probed.height > longest.height);
    let mut one_line_view = View::new(lavashell_test_fixtures::facts(), |ui| {
        ui.text("Display brightness", probe_modifier().max_lines(1));
    });
    assert_eq!(
        measure_size_that_fits(&mut one_line_view, zero, &mut measurer)?,
        measurer.measure("…", &one_line(), Dp::INFINITY)
    );
    Ok(())
}

#[test]
fn latin_text_in_a_right_to_left_layout_ends_with_its_punctuation_and_aligns_right()
-> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let style = TextStyle {
        layout_direction: LayoutDirection::RightToLeft,
        ..probe_style()
    };
    let text = "Hello!";
    let geometry = measurer.geometry(text, &style, 296.dp());
    assert!(left_edge(&geometry, 5..6) > left_edge(&geometry, 0..1));
    assert!(same_but_for_rounding_of_sums(
        right_edge(&geometry, 0..text.len()),
        296.dp()
    ));
    Ok(())
}

#[test]
fn a_start_aligned_text_in_a_right_to_left_layout_moves_left_when_aligned_to_its_end()
-> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let start = TextStyle {
        layout_direction: LayoutDirection::RightToLeft,
        ..probe_style()
    };
    let end = TextStyle {
        alignment: TextAlignment::End,
        ..start.clone()
    };
    let text = "Hello world";
    let at_start = measurer.geometry(text, &start, 296.dp());
    let at_end = measurer.geometry(text, &end, 296.dp());
    assert!(same_but_for_rounding_of_sums(
        left_edge(&at_end, 0..text.len()),
        Dp::ZERO
    ));
    assert!(left_edge(&at_start, 0..text.len()) > left_edge(&at_end, 0..text.len()));
    assert_eq!(at_start.size, at_end.size);
    Ok(())
}

#[test]
fn word_starts_point_at_each_word_and_skip_whitespace() -> Result<(), TestError> {
    let mut shaper = probe_shaper()?;
    let mut measurer = shaper.surface(test_surface()?);
    let style = TextStyle {
        max_lines: None,
        ..probe_style()
    };
    let text = "  café world  \nlavender, mint ";
    let geometry = measurer.geometry(text, &style, 500.dp());
    let expected = ["café", "world", "lavender", ",", "mint"]
        .iter()
        .map(|word| text.find(word))
        .collect::<Option<Vec<_>>>();
    assert!(expected.is_some());
    assert_eq!(geometry.word_starts, expected);
    Ok(())
}
