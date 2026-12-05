// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::{AxisSetting, AxisTag};
use lavashell_draw_fonts_aosp_matching::{
    FontMatcher, MatchRequest, MatchedFont, MatchedRun, NamedWeight,
};
use ndk::font::{Font, FontWeight};

pub(crate) struct NdkFontMatcher;

impl FontMatcher for NdkFontMatcher {
    fn match_font(&self, request: &MatchRequest<'_>) -> MatchedRun {
        let mut matcher = ndk::font::FontMatcher::new();
        matcher.set_style(ndk_weight(request.style.weight), request.style.italic);
        if let Some(locales) = request.locales {
            matcher.set_locales(locales);
        }
        let mut length = 0;
        let font = matcher.match_font(request.family, request.text, Some(&mut length));
        MatchedRun {
            font: matched_font(&font),
            length,
        }
    }
}

fn matched_font(font: &Font) -> MatchedFont {
    MatchedFont {
        path: font.path().to_owned(),
        collection_index: font.collection_index(),
        italic: font.is_italic(),
        axes: (0..font.axis_count())
            .map(|axis| AxisSetting {
                axis: AxisTag(font.axis_tag_at(axis).to_be_bytes()),
                value: font.axis_value_at(axis),
            })
            .collect(),
    }
}

fn ndk_weight(weight: NamedWeight) -> FontWeight {
    match weight {
        NamedWeight::Thin => FontWeight::THIN,
        NamedWeight::ExtraLight => FontWeight::EXTRA_LIGHT,
        NamedWeight::Light => FontWeight::LIGHT,
        NamedWeight::Normal => FontWeight::NORMAL,
        NamedWeight::Medium => FontWeight::MEDIUM,
        NamedWeight::SemiBold => FontWeight::SEMI_BOLD,
        NamedWeight::Bold => FontWeight::BOLD,
        NamedWeight::ExtraBold => FontWeight::EXTRA_BOLD,
        NamedWeight::Black => FontWeight::BLACK,
    }
}
