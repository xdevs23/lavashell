// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::AxisSetting;
use lavashell_enum_values::enum_with_values;
use std::ffi::CStr;
use std::path::PathBuf;

pub(crate) trait FontMatcher: Send + Sync {
    fn match_font(&self, request: &MatchRequest<'_>) -> MatchedRun;
}

pub(crate) struct MatchRequest<'r> {
    pub family: &'r CStr,
    pub style: MatchStyle,
    pub locales: Option<&'r CStr>,
    pub text: &'r [u16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MatchStyle {
    pub weight: NamedWeight,
    pub italic: bool,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum NamedWeight {
        Thin,
        ExtraLight,
        Light,
        Normal,
        Medium,
        SemiBold,
        Bold,
        ExtraBold,
        Black,
    }

    pub(crate) const ALL;
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MatchedFont {
    pub path: PathBuf,
    pub collection_index: usize,
    pub italic: bool,
    pub axes: Vec<AxisSetting>,
}

#[derive(Debug)]
pub(crate) struct MatchedRun {
    pub font: MatchedFont,
    pub length: u32,
}

impl MatchStyle {
    pub const NORMAL: Self = Self {
        weight: NamedWeight::Normal,
        italic: false,
    };

    pub fn every_named() -> impl Iterator<Item = Self> {
        (NamedWeight::ALL.into_iter())
            .flat_map(|weight| [false, true].map(|italic| Self { weight, italic }))
    }
}
