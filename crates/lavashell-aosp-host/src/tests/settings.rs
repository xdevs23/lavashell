// SPDX-License-Identifier: GPL-3.0-only
use super::system_colors::system_colors;
use super::warnings;
use crate::gestures::GestureReading;
use crate::layout_direction::LayoutDirectionReading;
use crate::scroll_factors::{ScrollFactorReading, ScrollFactors};
use crate::scroll_physics::ScrollPhysicsReading;
use crate::settings::{ConfigurationReading, HostConfiguration};
use crate::tests::TestError;
use crate::theme_fonts::ThemedFamilies;
use icu_locale_core::langid;
use lavashell_core::platform::{
    ColorScheme, GestureThresholds, LayoutDirection, ScrollPhysics, ScrollPhysicsError,
};
use lavashell_core::preferences::TextScaling;
use lavashell_core::units::{Dp, DpExt, DpPerSecond, NumberError, Positive, Sp, SpExt};
use lavashell_test_fixtures::system_palettes;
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

fn scroll_physics_reading() -> ScrollPhysicsReading {
    ScrollPhysicsReading {
        minimum_fling_pixels_per_second: 150,
        maximum_fling_pixels_per_second: 24_000,
        scroll_friction: 0.25,
        pixels_per_dp: 3.0,
    }
}

fn scroll_physics_in_dp() -> Result<ScrollPhysics, ScrollPhysicsError> {
    ScrollPhysics::new(DpPerSecond::new(50.0), DpPerSecond::new(8000.0), 0.25)
}

fn scroll_factor_reading() -> ScrollFactorReading {
    ScrollFactorReading {
        horizontal_pixels: 144.0,
        vertical_pixels: 192.0,
    }
}

fn scroll_factors() -> Result<ScrollFactors, NumberError> {
    Ok(ScrollFactors {
        horizontal_pixels: Positive::try_new(144.0)?,
        vertical_pixels: Positive::try_new(192.0)?,
    })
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
        scroll_physics: scroll_physics_reading(),
        scroll_factors: scroll_factor_reading(),
        system_colors: system_colors(),
        themed_families: ThemedFamilies::default(),
    }
}

fn configuration() -> Result<HostConfiguration, TestError> {
    Ok(HostConfiguration {
        color_scheme: ColorScheme::Light,
        locales: Vec::new(),
        text_scaling: TextScaling::table(unscaled_sizes()),
        layout_direction: Some(LayoutDirection::LeftToRight),
        gestures: Some(gestures()),
        scroll_physics: Some(scroll_physics_in_dp()?),
        scroll_factors: Ok(scroll_factors()?),
        system_palettes: system_palettes(),
        themed_families: ThemedFamilies::default(),
    })
}

#[test]
fn a_configuration_reading_keeps_the_night_mode_and_the_valid_locales() -> Result<(), TestError> {
    let reading = ConfigurationReading {
        night_mode_active: true,
        language_tags: vec!["en-US".to_owned(), "C".to_owned(), "de-AT".to_owned()],
        ..reading()
    };
    let configuration = HostConfiguration {
        color_scheme: ColorScheme::Dark,
        locales: vec![langid!("en-US"), langid!("de-AT")],
        ..configuration()?
    };
    assert_eq!(HostConfiguration::from(reading), configuration);
    Ok(())
}

#[test]
fn a_configuration_reading_without_the_night_mode_is_light() {
    let color_scheme = HostConfiguration::from(reading()).color_scheme;
    assert_eq!(color_scheme, ColorScheme::Light);
}

#[test]
fn a_configuration_reading_maps_the_text_sizes_and_sets_the_layout_direction()
-> Result<(), TestError> {
    let doubled_up_to_large = vec![(12.sp(), 24.dp()), (30.sp(), 38.dp()), (100.sp(), 100.dp())];
    let reading = ConfigurationReading {
        text_sizes: doubled_up_to_large.clone(),
        layout_direction: layout_direction_reading(RIGHT_TO_LEFT),
        ..reading()
    };
    let configuration = HostConfiguration {
        text_scaling: TextScaling::table(doubled_up_to_large),
        layout_direction: Some(LayoutDirection::RightToLeft),
        ..configuration()?
    };
    assert_eq!(HostConfiguration::from(reading), configuration);
    Ok(())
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
-> Result<(), TestError> {
    assert_eq!(HostConfiguration::from(reading()), configuration()?);
    Ok(())
}

#[test]
fn a_scroll_physics_reading_turns_its_pixel_speeds_into_dp_at_the_display_density()
-> Result<(), TestError> {
    let reading = ConfigurationReading {
        scroll_physics: ScrollPhysicsReading {
            minimum_fling_pixels_per_second: 100,
            maximum_fling_pixels_per_second: 4000,
            pixels_per_dp: 2.0,
            ..scroll_physics_reading()
        },
        ..reading()
    };
    let in_dp = ScrollPhysics::new(DpPerSecond::new(50.0), DpPerSecond::new(2000.0), 0.25)?;
    assert_eq!(HostConfiguration::from(reading).scroll_physics, Some(in_dp));
    Ok(())
}

#[test]
fn a_scroll_physics_reading_that_gives_no_scroll_physics_returns_none_and_a_warning()
-> Result<(), TestError> {
    let unusable = [
        ScrollPhysicsReading {
            pixels_per_dp: 0.0,
            ..scroll_physics_reading()
        },
        ScrollPhysicsReading {
            pixels_per_dp: f32::NAN,
            ..scroll_physics_reading()
        },
        ScrollPhysicsReading {
            minimum_fling_pixels_per_second: 0,
            ..scroll_physics_reading()
        },
        ScrollPhysicsReading {
            maximum_fling_pixels_per_second: 100,
            ..scroll_physics_reading()
        },
        ScrollPhysicsReading {
            scroll_friction: -0.015,
            ..scroll_physics_reading()
        },
        ScrollPhysicsReading {
            scroll_friction: f32::INFINITY,
            ..scroll_physics_reading()
        },
    ];
    for scroll_physics in unusable {
        let reading = ConfigurationReading {
            scroll_physics,
            ..reading()
        };
        let warned = warnings(|| {
            assert_eq!(HostConfiguration::from(reading).scroll_physics, None);
            Ok(())
        })?;
        assert_eq!(warned.len(), 1);
    }
    Ok(())
}

#[test]
fn a_scroll_factor_reading_keeps_the_pixels_of_each_axis_unconverted() -> Result<(), TestError> {
    let reading = ConfigurationReading {
        scroll_factors: ScrollFactorReading {
            horizontal_pixels: 0.5,
            vertical_pixels: 1000.0,
        },
        ..reading()
    };
    let in_pixels = ScrollFactors {
        horizontal_pixels: Positive::try_new(0.5)?,
        vertical_pixels: Positive::try_new(1000.0)?,
    };
    assert_eq!(
        HostConfiguration::from(reading).scroll_factors,
        Ok(in_pixels)
    );
    Ok(())
}

#[test]
fn a_scroll_factor_reading_without_a_positive_finite_factor_on_each_axis_is_unusable_without_a_warning()
-> Result<(), TestError> {
    let unusable_factors = [0.0, -0.0, -64.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let unusable = unusable_factors.into_iter().flat_map(|factor| {
        [
            ScrollFactorReading {
                horizontal_pixels: factor,
                ..scroll_factor_reading()
            },
            ScrollFactorReading {
                vertical_pixels: factor,
                ..scroll_factor_reading()
            },
        ]
    });
    for scroll_factors in unusable {
        let reading = ConfigurationReading {
            scroll_factors,
            ..reading()
        };
        let warned = warnings(|| {
            let converted = HostConfiguration::from(reading).scroll_factors;
            assert!(converted.is_err(), "{converted:?}");
            Ok(())
        })?;
        assert_eq!(warned, Vec::<String>::new());
    }
    Ok(())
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
