// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::preference_reader::PreferenceReader;
use crate::surface_records::SurfaceRecords;
use crate::surface_records::test_error::SurfaceRecordsTestError;
use crate::test_error::{TestError, TestResult};
use crate::view_actor::ViewError;
use icu_locale_core::langid;
use lavashell_core::animation::PlaybackRate;
use lavashell_core::geometry::Size;
use lavashell_core::preferences::{
    Appearance, ContrastPreference, MotionPreference, PreferenceValues, TextScaling,
};
use lavashell_core::surface::SurfaceId;
use lavashell_core::units::{Density, DpExt, SpExt};
use lavashell_platform::SurfaceEvent;
use std::time::Duration;

fn open_reader(records: &mut SurfaceRecords) -> Result<(SurfaceId, PreferenceReader), ViewError> {
    let (view, reader) = PreferenceReader::view(lavashell_test_fixtures::facts());
    let size = Size::new(100.dp(), 50.dp());
    Ok((records.open(view, size, Density::ONE, None)?, reader))
}

fn read(
    records: &mut SurfaceRecords,
    (surface, reader): &(SurfaceId, PreferenceReader),
) -> TestResult<PreferenceValues> {
    let view = (records.open_view_mut(*surface)).ok_or(SurfaceRecordsTestError::NotOpen)?;
    Ok(reader.values(view)?)
}

fn platform(
    records: &SurfaceRecords,
    surface: SurfaceId,
) -> Result<PlatformFacts, SurfaceRecordsTestError> {
    let view = (records.open_view(surface)).ok_or(SurfaceRecordsTestError::NotOpen)?;
    Ok(view.platform())
}

fn provide_setting(records: &mut SurfaceRecords, event: SettingsEvent) {
    records.change_setting(event);
    records.provide_settings();
}

fn color_scheme(color_scheme: Option<ColorScheme>) -> SettingsEvent {
    SettingsEvent::Appearance(Appearance {
        color_scheme,
        ..Appearance::default()
    })
}

#[test]
fn a_new_view_gets_the_overrides_in_place_of_the_preferences_of_the_host() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides {
        text_scaling: TextScaling::linear(1.5),
        motion: Some(MotionPreference::Full),
        reduced_transparency: Some(true),
        contrast: Some(ContrastPreference::More),
    });
    provide_setting(
        &mut records,
        SettingsEvent::Appearance(Appearance {
            motion: Some(MotionPreference::Reduced),
            ..Appearance::default()
        }),
    );
    let reader = open_reader(&mut records)?;
    assert_eq!(
        platform(&records, reader.0)?,
        lavashell_test_fixtures::facts()
    );
    let actual = read(&mut records, &reader)?;
    assert_eq!(actual.text_scaling.to_dp(12.sp()), 18.dp());
    assert_eq!(actual.motion, MotionPreference::Full);
    assert!(actual.reduced_transparency);
    assert_eq!(actual.contrast, ContrastPreference::More);
    Ok(())
}

#[test]
fn an_appearance_reaches_every_open_view_and_leaves_the_overrides_in_place() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides {
        motion: Some(MotionPreference::Full),
        ..PreferenceOverrides::default()
    });
    let readers = [open_reader(&mut records)?, open_reader(&mut records)?];
    provide_setting(
        &mut records,
        SettingsEvent::Appearance(Appearance {
            motion: Some(MotionPreference::Reduced),
            contrast: Some(ContrastPreference::More),
            color_scheme: None,
        }),
    );
    for reader in &readers {
        let actual = read(&mut records, reader)?;
        assert_eq!(actual.motion, MotionPreference::Full);
        assert_eq!(actual.contrast, ContrastPreference::More);
    }
    Ok(())
}

#[test]
fn an_appearance_leaves_the_preferences_it_does_not_carry_as_they_were() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let reader = open_reader(&mut records)?;
    provide_setting(
        &mut records,
        SettingsEvent::Appearance(Appearance {
            motion: Some(MotionPreference::Reduced),
            contrast: Some(ContrastPreference::More),
            color_scheme: None,
        }),
    );
    provide_setting(&mut records, color_scheme(Some(ColorScheme::Dark)));
    let actual = read(&mut records, &reader)?;
    assert_eq!(actual.motion, MotionPreference::Reduced);
    assert_eq!(actual.contrast, ContrastPreference::More);
    Ok(())
}

#[test]
fn a_text_scaling_from_the_host_changes_open_views_and_leaves_the_appearance_alone() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let reader = open_reader(&mut records)?;
    provide_setting(
        &mut records,
        SettingsEvent::Appearance(Appearance {
            motion: Some(MotionPreference::Reduced),
            ..Appearance::default()
        }),
    );
    let doubled = TextScaling::linear(2.0).ok_or(TestError::Missing("a valid text scaling"))?;
    provide_setting(&mut records, SettingsEvent::TextScaling(doubled));
    let actual = read(&mut records, &reader)?;
    assert_eq!(actual.text_scaling.to_dp(12.sp()), 24.dp());
    assert_eq!(actual.motion, MotionPreference::Reduced);
    Ok(())
}

#[test]
fn host_facts_replace_the_supplied_ones_while_the_host_has_them() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let (surface, _reader) = open_reader(&mut records)?;
    let supplied = lavashell_test_fixtures::facts();
    let other = match supplied.color_scheme {
        ColorScheme::Light => ColorScheme::Dark,
        ColorScheme::Dark => ColorScheme::Light,
    };
    provide_setting(&mut records, color_scheme(Some(other)));
    assert_eq!(platform(&records, surface)?.color_scheme, other);
    provide_setting(&mut records, SettingsEvent::KeyRepeat(None));
    assert_eq!(platform(&records, surface)?.key_repeat, None);
    provide_setting(&mut records, color_scheme(None));
    assert_eq!(
        platform(&records, surface)?.color_scheme,
        supplied.color_scheme
    );
    let (new, _reader) = open_reader(&mut records)?;
    assert_eq!(platform(&records, new)?.key_repeat, None);
    Ok(())
}

#[test]
fn languages_reported_by_the_host_replace_the_supplied_ones_unless_empty() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let (surface, _reader) = open_reader(&mut records)?;
    let reported = vec![langid!("pt-BR"), langid!("de")];
    provide_setting(&mut records, SettingsEvent::Locales(reported.clone()));
    assert_eq!(platform(&records, surface)?.locales, reported);
    provide_setting(&mut records, SettingsEvent::Locales(Vec::new()));
    assert_eq!(
        platform(&records, surface)?.locales,
        lavashell_test_fixtures::facts().locales
    );
    Ok(())
}

#[test]
fn a_layout_direction_from_the_host_replaces_the_supplied_one() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let (surface, _reader) = open_reader(&mut records)?;
    provide_setting(
        &mut records,
        SettingsEvent::LayoutDirection(LayoutDirection::RightToLeft),
    );
    assert_eq!(
        platform(&records, surface)?.layout_direction,
        LayoutDirection::RightToLeft
    );
    let (new, _reader) = open_reader(&mut records)?;
    assert_eq!(
        platform(&records, new)?.layout_direction,
        LayoutDirection::RightToLeft
    );
    Ok(())
}

#[test]
fn gestures_animation_speed_and_system_palettes_from_the_host_replace_the_supplied_ones()
-> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let (surface, _reader) = open_reader(&mut records)?;
    let gestures = GestureThresholds {
        slop: 6.dp(),
        long_press: Duration::from_millis(400),
        double_press: Duration::from_millis(250),
    };
    let speed = AnimationSpeed::Rate(PlaybackRate::try_new(2.0)?);
    provide_setting(&mut records, SettingsEvent::Gestures(gestures));
    provide_setting(&mut records, SettingsEvent::AnimationSpeed(speed));
    provide_setting(
        &mut records,
        SettingsEvent::SystemPalettes(lavashell_test_fixtures::system_palettes()),
    );
    let (new, _reader) = open_reader(&mut records)?;
    for view in [surface, new] {
        assert_eq!(
            platform(&records, view)?,
            PlatformFacts {
                slop: Some(gestures.slop),
                long_press: gestures.long_press,
                double_press: gestures.double_press,
                animation_speed: speed,
                system_palettes: Some(lavashell_test_fixtures::system_palettes()),
                ..lavashell_test_fixtures::facts()
            }
        );
    }
    Ok(())
}

#[test]
fn changed_settings_reach_the_open_views_together_once_provided() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let (surface, _reader) = open_reader(&mut records)?;
    records.change_setting(SettingsEvent::LayoutDirection(LayoutDirection::RightToLeft));
    records.change_setting(SettingsEvent::AnimationSpeed(AnimationSpeed::Off));
    assert_eq!(
        platform(&records, surface)?,
        lavashell_test_fixtures::facts()
    );
    records.provide_settings();
    let provided = PlatformFacts {
        layout_direction: LayoutDirection::RightToLeft,
        animation_speed: AnimationSpeed::Off,
        ..lavashell_test_fixtures::facts()
    };
    assert_eq!(platform(&records, surface)?, provided);
    Ok(())
}

#[test]
fn a_closed_surface_gets_no_settings() -> TestResult {
    let mut records = SurfaceRecords::new(PreferenceOverrides::default());
    let (surface, _reader) = open_reader(&mut records)?;
    assert!(records.handle(surface, &SurfaceEvent::Closed).is_some());
    provide_setting(&mut records, SettingsEvent::KeyRepeat(None));
    let view = (records.view_mut(surface)).ok_or(SurfaceRecordsTestError::NotOpen)?;
    assert_eq!(view.platform(), lavashell_test_fixtures::facts());
    Ok(())
}
