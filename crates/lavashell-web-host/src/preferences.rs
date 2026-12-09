// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::local::LocalReport;
use lavashell_core::platform::{COLOR_SCHEME, ColorScheme};
use lavashell_core::preferences::{
    CONTRAST, ContrastPreference, MOTION, MotionPreference, REDUCED_TRANSPARENCY,
};
use lavashell_enum_values::flag_set;

// https://www.w3.org/TR/2026/WD-mediaqueries-5-20260219/#mf-user-preferences
flag_set!(
    pub enum MediaQuery in MediaQueryMatches {
        PrefersDarkColorScheme => prefers_dark_color_scheme,
        PrefersReducedMotion => prefers_reduced_motion,
        PrefersMoreContrast => prefers_more_contrast,
        PrefersReducedTransparency => prefers_reduced_transparency,
    }
    pub const ALL;
);

impl MediaQueryMatches {
    pub(crate) fn local_reports(self) -> [LocalReport; 4] {
        let color_scheme = if self.prefers_dark_color_scheme() {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        };
        let motion = if self.prefers_reduced_motion() {
            MotionPreference::Reduced
        } else {
            MotionPreference::Full
        };
        let contrast = if self.prefers_more_contrast() {
            ContrastPreference::More
        } else {
            ContrastPreference::NoPreference
        };
        [
            LocalReport::value(&COLOR_SCHEME, color_scheme),
            LocalReport::value(&MOTION, motion),
            LocalReport::value(&CONTRAST, contrast),
            LocalReport::value(&REDUCED_TRANSPARENCY, self.prefers_reduced_transparency()),
        ]
    }
}

#[cfg(test)]
mod tests;
