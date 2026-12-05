// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::failure::DrawFailure;
use crate::failure::recorded_counts::count_recorded;
use crate::test_error::TestError;
use crate::test_font::{
    probe_style, probe_style_at, static_test_faces, test_font, variable_beside_static_faces,
};
use lavashell_core::prelude::{
    FeatureTag, FontFeature, FontFeatures, FontWeight, Sp, TextMeasurer, TextSpan,
};
use lavashell_test_fixtures::issued_surface_id;

const LABEL: &str = "Brightness";
const PROPORTIONAL_FIGURES: FeatureTag = lavashell_core::constant!(FeatureTag::try_new(*b"pnum"));

fn counted_by_its_misplaced_span() -> TextStyle<Dp> {
    TextStyle {
        spans: vec![TextSpan {
            range: 0..LABEL.len() + 1,
            weight: None,
            italic: false,
            family: None,
            features: None,
        }],
        ..probe_style()
    }
}

#[test]
fn a_surface_keeps_its_paragraphs_while_other_surfaces_lay_out_text() -> Result<(), TestError> {
    let failures = Failures::default();
    let layouts = || count_recorded(&failures, DrawFailure::MisplacedTextSpan);
    let mut shaper = Shaper::recording_into(&test_font()?, failures.clone())?;
    let (first, others) = (
        issued_surface_id(1)?,
        [issued_surface_id(2)?, issued_surface_id(3)?],
    );
    let label = counted_by_its_misplaced_span();
    let _measured = shaper.surface(first).measure(LABEL, &label, Dp::INFINITY);
    assert_eq!(layouts(), 1);
    for surface in others {
        for frame in 0_u16..3 {
            shaper.start_frame(surface);
            let width = Dp::new(300.0 + f64::from(frame));
            let _other_text = shaper
                .surface(surface)
                .measure("Contrast", &probe_style(), width);
        }
    }
    shaper.start_frame(first);
    let _measured_again = shaper.surface(first).measure(LABEL, &label, Dp::INFINITY);
    assert_eq!(layouts(), 1);
    let _on_another_surface = shaper
        .surface(others[0])
        .measure(LABEL, &label, Dp::INFINITY);
    assert_eq!(layouts(), 2);
    Ok(())
}

#[test]
fn a_text_beyond_what_shaping_addresses_and_used_up_face_ids_count_apart_from_numbers_out_of_range()
{
    let too_long = lavashell_draw_text::TextError::TextTooLong { length: usize::MAX };
    let used_up = lavashell_draw_text::TextError::FaceIdsUsedUp;
    assert_eq!(failure_of(&too_long), DrawFailure::TextTooLong);
    assert_eq!(failure_of(&used_up), DrawFailure::FaceIds);
}

#[test]
fn figures_measured_with_proportional_spacing_turned_on_are_laid_out_again_and_narrower()
-> Result<(), TestError> {
    let mut shaper = Shaper::new(&test_font()?)?;
    let mut surface = shaper.surface(issued_surface_id(1)?);
    let tabular = probe_style();
    let proportional = TextStyle {
        features: [FontFeature::on(PROPORTIONAL_FIGURES)].into(),
        ..tabular.clone()
    };
    let tabular_width = surface.measure("1111", &tabular, Dp::INFINITY).width;
    let proportional_width = surface.measure("1111", &proportional, Dp::INFINITY).width;
    assert!(proportional_width < tabular_width);
    assert_eq!(
        surface.measure("1111", &tabular, Dp::INFINITY).width,
        tabular_width
    );
    Ok(())
}

#[test]
fn a_span_shapes_with_its_own_features_and_otherwise_with_those_of_its_paragraph()
-> Result<(), TestError> {
    let mut shaper = Shaper::new(&test_font()?)?;
    let mut surface = shaper.surface(issued_surface_id(1)?);
    let proportional_features: FontFeatures = [FontFeature::on(PROPORTIONAL_FIGURES)].into();
    let span = |features| TextSpan {
        range: 0..2,
        weight: None,
        italic: false,
        family: None,
        features,
    };
    let tabular = probe_style();
    let proportional = TextStyle {
        features: proportional_features.clone(),
        ..tabular.clone()
    };
    let half_proportional = TextStyle {
        spans: vec![span(Some(proportional_features))],
        ..tabular.clone()
    };
    let inheriting = TextStyle {
        spans: vec![span(None)],
        ..proportional.clone()
    };
    let mut width = |style: &TextStyle<Dp>| surface.measure("1111", style, Dp::INFINITY).width;
    let (tabular_width, proportional_width) = (width(&tabular), width(&proportional));
    let half_width = width(&half_proportional);
    assert!(proportional_width < half_width && half_width < tabular_width);
    assert_eq!(width(&inheriting), proportional_width);
    Ok(())
}

#[test]
fn a_span_with_no_features_shapes_its_text_without_the_features_of_its_paragraph()
-> Result<(), TestError> {
    let mut shaper = Shaper::new(&test_font()?)?;
    let mut surface = shaper.surface(issued_surface_id(1)?);
    let tabular = probe_style();
    let proportional = TextStyle {
        features: [FontFeature::on(PROPORTIONAL_FIGURES)].into(),
        ..tabular.clone()
    };
    let half_proportional = TextStyle {
        spans: vec![TextSpan {
            range: 0..2,
            weight: None,
            italic: false,
            family: None,
            features: Some(FontFeatures::default()),
        }],
        ..proportional.clone()
    };
    let mut width = |style: &TextStyle<Dp>| surface.measure("1111", style, Dp::INFINITY).width;
    let (tabular_width, proportional_width) = (width(&tabular), width(&proportional));
    let half_width = width(&half_proportional);
    assert!(proportional_width < half_width && half_width < tabular_width);
    Ok(())
}

#[test]
fn a_weight_the_variable_face_of_a_family_covers_measures_at_that_weight_beside_static_faces()
-> Result<(), TestError> {
    let at = |value: f64| -> Result<TextStyle<Dp>, TestError> {
        Ok(TextStyle {
            weight: FontWeight::try_new(value)?,
            ..probe_style_at(Sp::new(32.0))
        })
    };
    let width = |fonts: &crate::Fonts, style: &TextStyle<Dp>| -> Result<Dp, TestError> {
        let mut shaper = Shaper::new(fonts)?;
        Ok((shaper.surface(issued_surface_id(1)?))
            .measure(LABEL, style, Dp::INFINITY)
            .width)
    };
    let between_the_static_faces = at(560.0)?;
    let mixed = width(&variable_beside_static_faces()?, &between_the_static_faces)?;
    assert_eq!(mixed, width(&test_font()?, &between_the_static_faces)?);
    let only_static = static_test_faces()?;
    assert!(width(&only_static, &at(400.0)?)? < mixed);
    assert!(mixed < width(&only_static, &at(700.0)?)?);
    Ok(())
}

#[test]
fn a_weight_crossfade_crossfades_spans_without_a_weight_and_keeps_the_weight_of_a_span_in_both_faces()
-> Result<(), TestError> {
    let mut shaper = Shaper::new(&static_test_faces()?)?;
    let mut surface = shaper.surface(issued_surface_id(1)?);
    let own_weight = 0..3;
    let without_weight = 3..6;
    let at = |weight: f64, spans: Vec<TextSpan>| -> Result<TextStyle<Dp>, TestError> {
        Ok(TextStyle {
            weight: FontWeight::try_new(weight)?,
            spans,
            ..probe_style_at(Sp::new(32.0))
        })
    };
    let span = |range, weight| TextSpan {
        range,
        weight,
        italic: false,
        family: None,
        features: None,
    };
    let mut cluster_widths = |style: &TextStyle<Dp>| -> Result<Vec<f64>, TestError> {
        let paragraph = (surface.paragraph(LABEL, style, Dp::INFINITY))
            .ok_or(TestError::Missing("paragraph"))?;
        Ok((paragraph.clusters().iter())
            .map(|cluster| cluster.width().get())
            .collect())
    };
    let regular = cluster_widths(&at(400.0, Vec::new())?)?;
    let bold = cluster_widths(&at(700.0, Vec::new())?)?;
    let spanned = vec![
        span(own_weight.clone(), Some(FontWeight::BOLD)),
        span(without_weight, None),
    ];
    let halfway = cluster_widths(&at(550.0, spanned)?)?;
    assert_eq!(halfway.len(), LABEL.len());
    let rounding_of_the_crossfade_of_two_advances = 1e-9;
    for (index, ((halfway, regular), bold)) in
        halfway.into_iter().zip(regular).zip(bold).enumerate()
    {
        let expected = if own_weight.contains(&index) {
            bold
        } else {
            f64::midpoint(regular, bold)
        };
        assert!(
            (halfway - expected).abs() < rounding_of_the_crossfade_of_two_advances,
            "{halfway} != {expected} at {index}"
        );
    }
    Ok(())
}
