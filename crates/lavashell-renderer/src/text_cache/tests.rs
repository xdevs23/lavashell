// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn ask(cache: &mut TextCache, texts: &[&str], layouts: &mut usize) {
    let style = TextStyle::new("sans-serif", 14.sp(), Color::WHITE).resolve_unscaled();
    for text in texts {
        assert!(
            cache
                .paragraph(text, &style, Dp::INFINITY, || {
                    *layouts += 1;
                    None
                })
                .is_none()
        );
    }
}

#[test]
fn a_text_cache_keeps_the_paragraphs_of_the_last_frame_as_the_text_grows_and_shrinks() {
    let mut cache = TextCache::default();
    let mut layouts = 0;
    ask(&mut cache, &["one", "two", "three"], &mut layouts);
    assert_eq!(layouts, 3);
    cache.start_frame();
    ask(&mut cache, &["one"], &mut layouts);
    assert_eq!(layouts, 3);
    cache.start_frame();
    ask(&mut cache, &["one", "two"], &mut layouts);
    assert_eq!(layouts, 4);
}

#[test]
fn a_colour_change_reuses_the_laid_out_paragraph() {
    let mut cache = TextCache::default();
    let white = TextStyle::new("sans-serif", 14.sp(), Color::WHITE).resolve_unscaled();
    let red = TextStyle {
        color: Color::rgb(0x00ff_0000),
        ..white.clone()
    };
    let mut layouts = 0;
    for style in [&white, &red] {
        assert!(
            cache
                .paragraph("Hi", style, Dp::INFINITY, || {
                    layouts += 1;
                    None
                })
                .is_none()
        );
    }
    assert_eq!(layouts, 1);
}

#[test]
fn a_change_of_font_features_lays_the_paragraph_out_again() {
    let mut cache = TextCache::default();
    let plain = TextStyle::new("monospace", 14.sp(), Color::WHITE).resolve_unscaled();
    let tabular = TextStyle {
        features: [FontFeature::on(FeatureTag::TABULAR_FIGURES)].into(),
        ..plain.clone()
    };
    let mut layouts = 0;
    for style in [&plain, &tabular, &plain, &tabular] {
        assert!(
            cache
                .paragraph("0123", style, Dp::INFINITY, || {
                    layouts += 1;
                    None
                })
                .is_none()
        );
    }
    assert_eq!(layouts, 2);
}
