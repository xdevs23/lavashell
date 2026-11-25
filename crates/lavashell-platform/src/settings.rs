// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::LanguageIdentifier;
use lavashell_actor::{Merge, MergeEffect};
use lavashell_core::platform::{
    AnimationSpeed, GestureThresholds, KeyRepeat, LayoutDirection, SystemPalettes,
};
use lavashell_core::preferences::{Appearance, TextScaling};
use std::mem::{self, Discriminant};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent {
    Appearance(Appearance),
    KeyRepeat(Option<KeyRepeat>),
    Locales(Vec<LanguageIdentifier>),
    TextScaling(TextScaling),
    LayoutDirection(LayoutDirection),
    Gestures(GestureThresholds),
    AnimationSpeed(AnimationSpeed),
    SystemPalettes(Arc<SystemPalettes>),
}

impl Merge for SettingsEvent {
    type Key = Discriminant<Self>;

    fn effect(&self) -> MergeEffect<Discriminant<Self>> {
        MergeEffect::Overwrites(mem::discriminant(self))
    }
}
