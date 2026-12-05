// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod font_matcher;
mod matched_fonts;
mod system_family;

pub use font_matcher::{
    FontMatcher, MatchRequest, MatchStyle, MatchedFont, MatchedRun, NamedWeight,
};
pub use matched_fonts::MatchedFonts;
