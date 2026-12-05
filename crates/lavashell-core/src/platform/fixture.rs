// SPDX-License-Identifier: GPL-3.0-only
use super::PlatformFacts;
use crate::units::DpExt;
use icu_locale_core::langid;

#[must_use]
pub fn facts() -> PlatformFacts {
    PlatformFacts {
        slop: Some(8.dp()),
        caret_width: Some(1.dp()),
        locales: vec![langid!("en")],
        ..PlatformFacts::default()
    }
}
