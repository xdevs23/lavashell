// SPDX-License-Identifier: GPL-3.0-only
use icu_casemap::TitlecaseMapper;
use icu_casemap::options::{TitlecaseOptions, TrailingCase};
use icu_locale_core::LanguageIdentifier;

pub fn titlecased(text: &str, locale: &LanguageIdentifier) -> String {
    let mut options = TitlecaseOptions::default();
    options.trailing_case = Some(TrailingCase::Unchanged);
    TitlecaseMapper::new()
        .titlecase_segment_to_string(text, locale, options)
        .into_owned()
}
