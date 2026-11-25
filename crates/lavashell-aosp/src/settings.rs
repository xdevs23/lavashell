// SPDX-License-Identifier: GPL-3.0-only
use crate::gestures::GestureReading;
use crate::host::AospReports;
use crate::layout_direction::LayoutDirectionReading;
use crate::system_colors::SystemColorsReading;
use icu_locale_core::{LanguageIdentifier, Locale};
use lavashell_core::platform::{
    AnimationSpeed, ColorScheme, GestureThresholds, LayoutDirection, SystemPalettes,
};
use lavashell_core::preferences::{Appearance, MotionPreference, TextScaling};
use lavashell_core::units::{Dp, Sp};
use lavashell_platform::SettingsEvent;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct HostConfiguration {
    pub color_scheme: ColorScheme,
    pub locales: Vec<LanguageIdentifier>,
    pub text_scaling: Option<TextScaling>,
    pub layout_direction: Option<LayoutDirection>,
    pub gestures: Option<GestureThresholds>,
    pub system_palettes: Arc<SystemPalettes>,
}

pub(crate) struct ConfigurationReading {
    pub(crate) night_mode_active: bool,
    pub(crate) language_tags: Vec<String>,
    pub(crate) text_sizes: Vec<(Sp, Dp)>,
    pub(crate) layout_direction: LayoutDirectionReading,
    pub(crate) gestures: GestureReading,
    pub(crate) system_colors: SystemColorsReading,
}

#[derive(Debug, thiserror::Error)]
enum UnusableReading {
    #[error("AOSP reported the text sizes {0:?}, which give no text scaling")]
    TextSizes(Vec<(Sp, Dp)>),
    #[error("AOSP reported the gesture values {0:?}, which give no gesture thresholds")]
    Gestures(GestureReading),
    #[error("AOSP reported the layout direction values {0:?}, which give no layout direction")]
    LayoutDirection(LayoutDirectionReading),
}

impl From<ConfigurationReading> for HostConfiguration {
    fn from(reading: ConfigurationReading) -> Self {
        let color_scheme = if reading.night_mode_active {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        };
        let locales = (reading.language_tags.into_iter())
            .filter_map(|tag| tag.parse::<Locale>().ok())
            .map(|locale| locale.id)
            .collect();
        let text_scaling = usable(
            TextScaling::table(reading.text_sizes.iter().copied())
                .ok_or(UnusableReading::TextSizes(reading.text_sizes)),
        );
        let gestures = usable(
            (reading.gestures.thresholds()).ok_or(UnusableReading::Gestures(reading.gestures)),
        );
        let layout_direction = usable(
            (reading.layout_direction.layout_direction())
                .ok_or(UnusableReading::LayoutDirection(reading.layout_direction)),
        );
        Self {
            color_scheme,
            locales,
            text_scaling,
            layout_direction,
            gestures,
            system_palettes: Arc::new(SystemPalettes::from(reading.system_colors)),
        }
    }
}

fn usable<T>(converted: Result<T, UnusableReading>) -> Option<T> {
    converted
        .inspect_err(|reading| {
            log::warn!("{reading}, so views use the setting reported before");
        })
        .ok()
}

#[derive(Default)]
pub(crate) struct ReportedSettings {
    appearance: Appearance,
}

impl ReportedSettings {
    pub(crate) fn report_start(
        &mut self,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
        reports: &AospReports,
    ) {
        self.appearance.motion = Some(motion_preference_at(animation_speed));
        self.report_configuration(configuration, reports);
        reports.report(SettingsEvent::AnimationSpeed(animation_speed));
    }

    pub(crate) fn report_configuration(
        &mut self,
        configuration: HostConfiguration,
        reports: &AospReports,
    ) {
        let appearance = Appearance {
            color_scheme: Some(configuration.color_scheme),
            ..self.appearance
        };
        self.report_appearance(appearance, reports);
        reports.report(SettingsEvent::Locales(configuration.locales));
        if let Some(text_scaling) = configuration.text_scaling {
            reports.report(SettingsEvent::TextScaling(text_scaling));
        }
        if let Some(layout_direction) = configuration.layout_direction {
            reports.report(SettingsEvent::LayoutDirection(layout_direction));
        }
        if let Some(gestures) = configuration.gestures {
            reports.report(SettingsEvent::Gestures(gestures));
        }
        reports.report(SettingsEvent::SystemPalettes(configuration.system_palettes));
    }

    pub(crate) fn report_animation_speed(
        &mut self,
        animation_speed: AnimationSpeed,
        reports: &AospReports,
    ) {
        let appearance = Appearance {
            motion: Some(motion_preference_at(animation_speed)),
            ..self.appearance
        };
        self.report_appearance(appearance, reports);
        reports.report(SettingsEvent::AnimationSpeed(animation_speed));
    }

    fn report_appearance(&mut self, appearance: Appearance, reports: &AospReports) {
        self.appearance = appearance;
        reports.report(SettingsEvent::Appearance(appearance));
    }
}

fn motion_preference_at(animation_speed: AnimationSpeed) -> MotionPreference {
    match animation_speed {
        AnimationSpeed::Off => MotionPreference::Reduced,
        AnimationSpeed::Rate(_) => MotionPreference::Full,
    }
}
