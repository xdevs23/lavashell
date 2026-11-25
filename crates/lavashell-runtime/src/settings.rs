// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::LanguageIdentifier;
use lavashell_core::platform::{
    AnimationSpeed, ColorScheme, GestureThresholds, KeyRepeat, LayoutDirection, PlatformFacts,
    SystemPalettes,
};
use lavashell_core::preferences::{PreferenceOverrides, PreferenceSource};
use lavashell_core::view::View;
use lavashell_platform::SettingsEvent;
use std::sync::Arc;

pub(crate) struct HostSettings {
    preferences: PreferenceSource,
    facts: HostFacts,
}

#[derive(Default)]
struct HostFacts {
    key_repeat: HostRepeat,
    color_scheme: Option<ColorScheme>,
    locales: Vec<LanguageIdentifier>,
    layout_direction: Option<LayoutDirection>,
    gestures: Option<GestureThresholds>,
    animation_speed: Option<AnimationSpeed>,
    system_palettes: Option<Arc<SystemPalettes>>,
}

#[derive(Clone, Copy, Default)]
enum HostRepeat {
    #[default]
    Unreported,
    Reported(Option<KeyRepeat>),
}

impl HostSettings {
    pub fn new(overrides: PreferenceOverrides) -> Self {
        let mut preferences = PreferenceSource::default();
        preferences.set_overrides(overrides);
        Self {
            preferences,
            facts: HostFacts::default(),
        }
    }

    pub fn change(&mut self, event: SettingsEvent) {
        match event {
            SettingsEvent::Appearance(appearance) => {
                let system = appearance.applied_to(self.preferences.system());
                self.preferences.set_system(system);
                self.facts.color_scheme = appearance.color_scheme;
            }
            SettingsEvent::KeyRepeat(repeat) => {
                self.facts.key_repeat = HostRepeat::Reported(repeat);
            }
            SettingsEvent::Locales(locales) => self.facts.locales = locales,
            SettingsEvent::TextScaling(text_scaling) => {
                let system = self.preferences.system().with_text_scaling(text_scaling);
                self.preferences.set_system(system);
            }
            SettingsEvent::LayoutDirection(direction) => {
                self.facts.layout_direction = Some(direction);
            }
            SettingsEvent::Gestures(gestures) => self.facts.gestures = Some(gestures),
            SettingsEvent::AnimationSpeed(speed) => self.facts.animation_speed = Some(speed),
            SettingsEvent::SystemPalettes(palettes) => {
                self.facts.system_palettes = Some(palettes);
            }
        }
    }

    pub fn provide<'a>(&self, views: impl IntoIterator<Item = (&'a View, &'a PlatformFacts)>) {
        let values = self.preferences.values();
        for (view, supplied) in views {
            view.provide_preferences(&values);
            view.provide_platform(self.facts.applied_to(supplied));
        }
    }
}

impl HostFacts {
    fn applied_to(&self, supplied: &PlatformFacts) -> PlatformFacts {
        let mut facts = supplied.clone();
        if let HostRepeat::Reported(repeat) = self.key_repeat {
            facts.key_repeat = repeat;
        }
        if let Some(scheme) = self.color_scheme {
            facts.color_scheme = scheme;
        }
        if !self.locales.is_empty() {
            facts.locales.clone_from(&self.locales);
        }
        if let Some(direction) = self.layout_direction {
            facts.layout_direction = direction;
        }
        if let Some(gestures) = self.gestures {
            facts.slop = Some(gestures.slop);
            facts.long_press = gestures.long_press;
            facts.double_press = gestures.double_press;
        }
        if let Some(speed) = self.animation_speed {
            facts.animation_speed = speed;
        }
        if let Some(palettes) = &self.system_palettes {
            facts.system_palettes = Some(Arc::clone(palettes));
        }
        facts
    }
}

#[cfg(test)]
mod tests;
