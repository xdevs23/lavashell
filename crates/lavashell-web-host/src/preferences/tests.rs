// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestResult;
use lavashell_core::FlagSet;
use lavashell_test_fixtures::{Reported, read_report};

fn assert_reports(
    matches: MediaQueryMatches,
    color_scheme: ColorScheme,
    motion: MotionPreference,
    contrast: ContrastPreference,
    reduced_transparency: bool,
) -> TestResult {
    let [scheme, moving, contrasting, transparency] = matches.local_reports();
    assert_eq!(
        read_report(&scheme, &COLOR_SCHEME)?,
        Reported::Value(color_scheme)
    );
    assert_eq!(read_report(&moving, &MOTION)?, Reported::Value(motion));
    assert_eq!(
        read_report(&contrasting, &CONTRAST)?,
        Reported::Value(contrast)
    );
    assert_eq!(
        read_report(&transparency, &REDUCED_TRANSPARENCY)?,
        Reported::Value(reduced_transparency)
    );
    Ok(())
}

#[test]
fn no_matching_media_query_reports_the_light_full_motion_defaults() -> TestResult {
    assert_reports(
        MediaQueryMatches::default(),
        ColorScheme::Light,
        MotionPreference::Full,
        ContrastPreference::NoPreference,
        false,
    )
}

#[test]
fn each_matching_media_query_reports_its_preference() -> TestResult {
    assert_reports(
        MediaQueryMatches::all(),
        ColorScheme::Dark,
        MotionPreference::Reduced,
        ContrastPreference::More,
        true,
    )?;
    assert_reports(
        MediaQueryMatches::new([MediaQuery::PrefersReducedMotion]),
        ColorScheme::Light,
        MotionPreference::Reduced,
        ContrastPreference::NoPreference,
        false,
    )
}
