// SPDX-License-Identifier: GPL-3.0-only
use crate::host::AospReports;
use icu_locale_core::{LanguageIdentifier, Locale};
use lavashell_core::platform::{ColorScheme, LayoutDirection};
use lavashell_core::preferences::{Appearance, TextScaling};
use lavashell_core::units::{Dp, Sp};
use lavashell_platform::SettingsEvent;

#[derive(Clone, Debug, PartialEq)]
pub struct HostConfiguration {
    pub color_scheme: ColorScheme,
    pub locales: Vec<LanguageIdentifier>,
    pub text_scaling: Option<TextScaling>,
    pub layout_direction: LayoutDirection,
}

pub(crate) struct ConfigurationReading {
    pub(crate) night_mode_active: bool,
    pub(crate) language_tags: Vec<String>,
    pub(crate) text_sizes: Vec<(Sp, Dp)>,
    pub(crate) layout_direction: LayoutDirection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionPreference {
    Full,
    Reduced,
}

impl MotionPreference {
    fn is_reduced(self) -> bool {
        self == Self::Reduced
    }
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
        let text_scaling = TextScaling::table(reading.text_sizes.iter().copied());
        if text_scaling.is_none() {
            log::warn!(
                "the text sizes reported by AOSP form no text scaling, so views keep the one \
                 reported before: {:?}",
                reading.text_sizes
            );
        }
        Self {
            color_scheme,
            locales,
            text_scaling,
            layout_direction: reading.layout_direction,
        }
    }
}

pub(crate) struct ReportedSettings {
    appearance: Appearance,
}

impl ReportedSettings {
    pub(crate) fn new(motion_preference: MotionPreference) -> Self {
        Self {
            appearance: Appearance {
                reduced_motion: Some(motion_preference.is_reduced()),
                ..Appearance::default()
            },
        }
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
        reports.report(SettingsEvent::LayoutDirection(
            configuration.layout_direction,
        ));
    }

    pub(crate) fn report_motion_preference(
        &mut self,
        motion_preference: MotionPreference,
        reports: &AospReports,
    ) {
        let appearance = Appearance {
            reduced_motion: Some(motion_preference.is_reduced()),
            ..self.appearance
        };
        self.report_appearance(appearance, reports);
    }

    fn report_appearance(&mut self, appearance: Appearance, reports: &AospReports) {
        self.appearance = appearance;
        reports.report(SettingsEvent::Appearance(appearance));
    }
}
