// SPDX-License-Identifier: GPL-3.0-only
use super::system_colors::system_colors;
use super::warnings;
use crate::gestures::GestureReading;
use crate::layout_direction::LayoutDirectionReading;
use crate::platform::TestError;
use crate::settings::{ConfigurationReading, HostConfiguration};
use crate::theme_fonts::ThemedFamilies;
use icu_locale_core::langid;
use lavashell_core::platform::fixture::system_palettes;
use lavashell_core::platform::{ColorScheme, GestureThresholds, LayoutDirection};
use lavashell_core::preferences::TextScaling;
use lavashell_core::units::{Dp, DpExt, Sp, SpExt};
use std::time::Duration;

fn gesture_reading() -> GestureReading {
    GestureReading {
        slop: 8.dp(),
        long_press_milliseconds: 400,
        double_tap_milliseconds: 300,
    }
}

fn gestures() -> GestureThresholds {
    GestureThresholds {
        slop: 8.dp(),
        long_press: Duration::from_millis(400),
        double_press: Duration::from_millis(300),
    }
}

const LEFT_TO_RIGHT: i32 = 0;
const RIGHT_TO_LEFT: i32 = 1;

fn layout_direction_reading(direction: i32) -> LayoutDirectionReading {
    LayoutDirectionReading {
        direction,
        left_to_right: LEFT_TO_RIGHT,
        right_to_left: RIGHT_TO_LEFT,
    }
}

fn unscaled_sizes() -> Vec<(Sp, Dp)> {
    vec![(12.sp(), 12.dp()), (30.sp(), 30.dp())]
}

fn reading() -> ConfigurationReading {
    ConfigurationReading {
        night_mode_active: false,
        language_tags: Vec::new(),
        text_sizes: unscaled_sizes(),
        layout_direction: layout_direction_reading(LEFT_TO_RIGHT),
        gestures: gesture_reading(),
        system_colors: system_colors(),
        themed_families: ThemedFamilies::default(),
    }
}

fn configuration() -> HostConfiguration {
    HostConfiguration {
        color_scheme: ColorScheme::Light,
        locales: Vec::new(),
        text_scaling: TextScaling::table(unscaled_sizes()),
        layout_direction: Some(LayoutDirection::LeftToRight),
        gestures: Some(gestures()),
        system_palettes: system_palettes(),
        themed_families: ThemedFamilies::default(),
    }
}

#[test]
fn a_configuration_reading_keeps_the_night_mode_and_the_valid_locales() {
    let reading = ConfigurationReading {
        night_mode_active: true,
        language_tags: vec!["en-US".to_owned(), "C".to_owned(), "de-AT".to_owned()],
        ..reading()
    };
    let configuration = HostConfiguration {
        color_scheme: ColorScheme::Dark,
        locales: vec![langid!("en-US"), langid!("de-AT")],
        ..configuration()
    };
    assert_eq!(HostConfiguration::from(reading), configuration);
}

#[test]
fn a_configuration_reading_without_the_night_mode_is_light() {
    let color_scheme = HostConfiguration::from(reading()).color_scheme;
    assert_eq!(color_scheme, ColorScheme::Light);
}

#[test]
fn a_configuration_reading_maps_the_text_sizes_and_sets_the_layout_direction() {
    let doubled_up_to_large = vec![(12.sp(), 24.dp()), (30.sp(), 38.dp()), (100.sp(), 100.dp())];
    let reading = ConfigurationReading {
        text_sizes: doubled_up_to_large.clone(),
        layout_direction: layout_direction_reading(RIGHT_TO_LEFT),
        ..reading()
    };
    let configuration = HostConfiguration {
        text_scaling: TextScaling::table(doubled_up_to_large),
        layout_direction: Some(LayoutDirection::RightToLeft),
        ..configuration()
    };
    assert_eq!(HostConfiguration::from(reading), configuration);
}

#[test]
fn text_sizes_that_form_no_scaling_return_no_text_scaling_and_a_warning() -> Result<(), TestError> {
    let reading = ConfigurationReading {
        text_sizes: vec![(12.sp(), 0.dp())],
        ..reading()
    };
    let warned = warnings(|| {
        assert_eq!(HostConfiguration::from(reading).text_scaling, None);
        Ok(())
    })?;
    assert_eq!(warned.len(), 1);
    Ok(())
}

#[test]
fn a_configuration_reading_keeps_the_gestures_and_fills_each_system_palette_from_its_aosp_palette()
{
    assert_eq!(HostConfiguration::from(reading()), configuration());
}

#[test]
fn a_gesture_reading_with_a_negative_timeout_returns_no_gestures_and_a_warning()
-> Result<(), TestError> {
    let reading = ConfigurationReading {
        gestures: GestureReading {
            double_tap_milliseconds: -1,
            ..gesture_reading()
        },
        ..reading()
    };
    let warned = warnings(|| {
        assert_eq!(HostConfiguration::from(reading).gestures, None);
        Ok(())
    })?;
    assert_eq!(warned.len(), 1);
    Ok(())
}

#[test]
fn a_layout_direction_that_is_neither_published_direction_returns_no_direction_and_a_warning()
-> Result<(), TestError> {
    let reading = ConfigurationReading {
        layout_direction: layout_direction_reading(RIGHT_TO_LEFT + 1),
        ..reading()
    };
    let warned = warnings(|| {
        assert_eq!(HostConfiguration::from(reading).layout_direction, None);
        Ok(())
    })?;
    assert_eq!(warned.len(), 1);
    Ok(())
}
