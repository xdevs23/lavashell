// SPDX-License-Identifier: GPL-3.0-only
use super::warnings;
use crate::platform::TestError;
use crate::settings::{ConfigurationReading, HostConfiguration};
use icu_locale_core::langid;
use lavashell_core::platform::{ColorScheme, LayoutDirection};
use lavashell_core::preferences::TextScaling;
use lavashell_core::units::{Dp, DpExt, Sp, SpExt};

fn unscaled_sizes() -> Vec<(Sp, Dp)> {
    vec![(12.sp(), 12.dp()), (30.sp(), 30.dp())]
}

fn reading() -> ConfigurationReading {
    ConfigurationReading {
        night_mode_active: false,
        language_tags: Vec::new(),
        text_sizes: unscaled_sizes(),
        layout_direction: LayoutDirection::LeftToRight,
    }
}

fn configuration() -> HostConfiguration {
    HostConfiguration {
        color_scheme: ColorScheme::Light,
        locales: Vec::new(),
        text_scaling: TextScaling::table(unscaled_sizes()),
        layout_direction: LayoutDirection::LeftToRight,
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
fn a_configuration_reading_maps_the_text_sizes_and_keeps_the_layout_direction() {
    let doubled_up_to_large = vec![(12.sp(), 24.dp()), (30.sp(), 38.dp()), (100.sp(), 100.dp())];
    let reading = ConfigurationReading {
        text_sizes: doubled_up_to_large.clone(),
        layout_direction: LayoutDirection::RightToLeft,
        ..reading()
    };
    let configuration = HostConfiguration {
        text_scaling: TextScaling::table(doubled_up_to_large),
        layout_direction: LayoutDirection::RightToLeft,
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
