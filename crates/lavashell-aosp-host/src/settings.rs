// SPDX-License-Identifier: GPL-3.0-only
use crate::drawn_families::DrawnFamilies;
use crate::gestures::GestureReading;
use crate::host::AospReports;
use crate::layout_direction::LayoutDirectionReading;
use crate::native_api::NativeApi;
use crate::scroll_factors::{ScrollFactorReading, ScrollFactors, UnusableScrollFactors};
use crate::scroll_physics::{ScrollPhysicsReading, UnusableScrollPhysics};
use crate::system_colors::SystemColorsReading;
use crate::theme_fonts::ThemedFamilies;
use icu_locale_core::{LanguageIdentifier, Locale};
use lavashell_core::local::LocalReport;
use lavashell_core::platform::{
    ANIMATION_SPEED, AnimationSpeed, COLOR_SCHEME, ColorScheme, FONT_ROLES, GestureThresholds,
    LAYOUT_DIRECTION, LOCALES, LayoutDirection, SCROLL_PHYSICS, SYSTEM_PALETTES, ScrollPhysics,
    SystemPalettes, report_gestures,
};
use lavashell_core::preferences::{MOTION, MotionPreference, TEXT_SCALING, TextScaling};
use lavashell_core::units::{Dp, Sp};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct HostConfiguration {
    pub color_scheme: ColorScheme,
    pub locales: Vec<LanguageIdentifier>,
    pub text_scaling: Option<TextScaling>,
    pub layout_direction: Option<LayoutDirection>,
    pub gestures: Option<GestureThresholds>,
    pub scroll_physics: Option<ScrollPhysics>,
    pub scroll_factors: Result<ScrollFactors, UnusableScrollFactors>,
    pub system_palettes: Arc<SystemPalettes>,
    pub themed_families: ThemedFamilies,
}

pub struct ConfigurationReading {
    pub night_mode_active: bool,
    pub language_tags: Vec<String>,
    pub text_sizes: Vec<(Sp, Dp)>,
    pub layout_direction: LayoutDirectionReading,
    pub gestures: GestureReading,
    pub scroll_physics: ScrollPhysicsReading,
    pub scroll_factors: ScrollFactorReading,
    pub system_colors: SystemColorsReading,
    pub themed_families: ThemedFamilies,
}

#[derive(Debug, thiserror::Error)]
enum UnusableReading {
    #[error("AOSP reported the text sizes {0:?}, which give no text scaling")]
    TextSizes(Vec<(Sp, Dp)>),
    #[error("AOSP reported the gesture values {0:?}, which give no gesture thresholds")]
    Gestures(GestureReading),
    #[error("AOSP reported the scroll values {reading:?}, which give no scroll physics")]
    ScrollPhysics {
        reading: ScrollPhysicsReading,
        #[source]
        unusable: UnusableScrollPhysics,
    },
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
        let scroll_physics = usable(reading.scroll_physics.scroll_physics().map_err(|unusable| {
            UnusableReading::ScrollPhysics {
                reading: reading.scroll_physics,
                unusable,
            }
        }));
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
            scroll_physics,
            scroll_factors: reading.scroll_factors.scroll_factors(),
            system_palettes: Arc::new(SystemPalettes::from(reading.system_colors)),
            themed_families: reading.themed_families,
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

pub(crate) fn apply_configuration<P: NativeApi>(
    configuration: HostConfiguration,
    drawn_families: &DrawnFamilies,
    reports: &AospReports<P>,
) -> Result<ScrollFactors, UnusableScrollFactors> {
    let HostConfiguration {
        color_scheme,
        locales,
        text_scaling,
        layout_direction,
        gestures,
        scroll_physics,
        scroll_factors,
        system_palettes,
        themed_families,
    } = configuration;
    reports.report(LocalReport::value(&COLOR_SCHEME, color_scheme));
    reports.report(LocalReport::value(&LOCALES, locales));
    if let Some(text_scaling) = text_scaling {
        reports.report(LocalReport::value(&TEXT_SCALING, text_scaling));
    }
    if let Some(layout_direction) = layout_direction {
        reports.report(LocalReport::value(&LAYOUT_DIRECTION, layout_direction));
    }
    for report in gestures.into_iter().flat_map(report_gestures) {
        reports.report(report);
    }
    if let Some(scroll_physics) = scroll_physics {
        reports.report(LocalReport::value(&SCROLL_PHYSICS, scroll_physics));
    }
    reports.report(LocalReport::value(&SYSTEM_PALETTES, Some(system_palettes)));
    let font_roles = drawn_families.font_roles(&themed_families);
    reports.report(LocalReport::value(&FONT_ROLES, font_roles));
    scroll_factors
}

pub(crate) fn report_animation_speed<P: NativeApi>(
    animation_speed: AnimationSpeed,
    reports: &AospReports<P>,
) {
    let motion = motion_preference_at(animation_speed);
    reports.report(LocalReport::value(&MOTION, motion));
    reports.report(LocalReport::value(&ANIMATION_SPEED, animation_speed));
}

fn motion_preference_at(animation_speed: AnimationSpeed) -> MotionPreference {
    match animation_speed {
        AnimationSpeed::Off => MotionPreference::Reduced,
        AnimationSpeed::Rate(_) => MotionPreference::Full,
    }
}
