// SPDX-License-Identifier: GPL-3.0-only

use crate::local::{HostLocal, LocalReport};
use crate::platform::ColorScheme;
use crate::units::{Dp, Positive, Sp};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum Scaling {
    Linear(f64),
    Table(
        #[cfg_attr(feature = "serde", serde(with = "crate::encoding::shared_slice"))]
        Arc<[(Sp, Dp)]>,
    ),
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "Scaling", into = "Scaling")
)]
pub struct TextScaling(Scaling);

#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TextScalingError {
    #[error("a linear text scaling needs a finite factor above zero")]
    Factor,
    #[error("a text scaling table needs finite sizes above zero, with increasing font sizes")]
    Table,
}

#[cfg(feature = "serde")]
impl TryFrom<Scaling> for TextScaling {
    type Error = TextScalingError;

    fn try_from(scaling: Scaling) -> Result<Self, TextScalingError> {
        match scaling {
            Scaling::Linear(factor) => Self::linear(factor).ok_or(TextScalingError::Factor),
            Scaling::Table(points) => Self::checked_table(points).ok_or(TextScalingError::Table),
        }
    }
}

#[cfg(feature = "serde")]
impl From<TextScaling> for Scaling {
    fn from(scaling: TextScaling) -> Self {
        scaling.0
    }
}

impl Default for TextScaling {
    fn default() -> Self {
        Self(Scaling::Linear(1.0))
    }
}

impl TextScaling {
    #[must_use]
    pub fn linear(factor: f64) -> Option<Self> {
        positive(factor).then_some(Self(Scaling::Linear(factor)))
    }

    #[must_use]
    pub fn table(points: impl IntoIterator<Item = (Sp, Dp)>) -> Option<Self> {
        Self::checked_table(points.into_iter().collect())
    }

    fn checked_table(points: Arc<[(Sp, Dp)]>) -> Option<Self> {
        let valid = !points.is_empty()
            && points
                .iter()
                .all(|(sp, dp)| positive(sp.get()) && positive(dp.get()))
            && points.is_sorted_by(|from, to| from.0 < to.0);
        valid.then_some(Self(Scaling::Table(points)))
    }

    #[must_use]
    pub fn to_dp(&self, size: Sp) -> Dp {
        let scaled = match &self.0 {
            Scaling::Linear(factor) => Dp::new(size.get() * factor),
            Scaling::Table(points) => interpolated(points, size),
        };
        if scaled.is_finite() && scaled > Dp::ZERO {
            scaled
        } else {
            Dp::new(size.get())
        }
    }
}

fn positive(value: f64) -> bool {
    Positive::try_new(value).is_ok()
}

fn interpolated(points: &[(Sp, Dp)], size: Sp) -> Dp {
    let above = points.partition_point(|(sp, _)| *sp < size);
    let below = above
        .checked_sub(1)
        .and_then(|index| points.get(index))
        .copied();
    match points.get(above) {
        Some(&(next_font, next_scaled)) => {
            let (previous_font, previous_scaled) = below.unwrap_or((Sp::ZERO, Dp::ZERO));
            let span = next_font.get() - previous_font.get();
            let progress = (size.get() - previous_font.get()) / span;
            previous_scaled * (1.0 - progress) + next_scaled * progress
        }
        None => below.map_or(Dp::new(size.get()), |(last_font, last_scaled)| {
            last_scaled * (size.get() / last_font.get())
        }),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ContrastPreference {
    #[default]
    NoPreference,
    More,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MotionPreference {
    #[default]
    Full,
    Reduced,
}

pub static TEXT_SCALING: HostLocal<TextScaling> = HostLocal::new(TextScaling::default);

pub static MOTION: HostLocal<MotionPreference> = HostLocal::new(MotionPreference::default);

pub static REDUCED_TRANSPARENCY: HostLocal<bool> = HostLocal::new(|| false);
pub static CONTRAST: HostLocal<ContrastPreference> = HostLocal::new(ContrastPreference::default);

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PreferenceValues {
    pub text_scaling: TextScaling,
    pub motion: MotionPreference,
    pub reduced_transparency: bool,
    pub contrast: ContrastPreference,
}

impl PreferenceValues {
    #[must_use]
    pub fn with_text_scaling(&self, text_scaling: TextScaling) -> Self {
        Self {
            text_scaling,
            ..self.clone()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub motion: Option<MotionPreference>,
    pub contrast: Option<ContrastPreference>,
    pub color_scheme: Option<ColorScheme>,
}

impl Appearance {
    #[must_use]
    pub fn applied_to(self, system: &PreferenceValues) -> PreferenceValues {
        PreferenceValues {
            motion: self.motion.unwrap_or(system.motion),
            contrast: self.contrast.unwrap_or(system.contrast),
            ..system.clone()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreferenceOverrides {
    pub text_scaling: Option<TextScaling>,
    pub motion: Option<MotionPreference>,
    pub reduced_transparency: Option<bool>,
    pub contrast: Option<ContrastPreference>,
}

impl PreferenceOverrides {
    fn apply(&self, system: &PreferenceValues) -> PreferenceValues {
        PreferenceValues {
            text_scaling: self
                .text_scaling
                .clone()
                .unwrap_or_else(|| system.text_scaling.clone()),
            motion: self.motion.unwrap_or(system.motion),
            reduced_transparency: self
                .reduced_transparency
                .unwrap_or(system.reduced_transparency),
            contrast: self.contrast.unwrap_or(system.contrast),
        }
    }

    pub fn reports(&self) -> impl Iterator<Item = LocalReport> {
        let Self {
            text_scaling,
            motion,
            reduced_transparency,
            contrast,
        } = self;
        [
            (text_scaling.clone()).map(|scaling| LocalReport::value(&TEXT_SCALING, scaling)),
            motion.map(|motion| LocalReport::value(&MOTION, motion)),
            reduced_transparency.map(|reduced| LocalReport::value(&REDUCED_TRANSPARENCY, reduced)),
            contrast.map(|contrast| LocalReport::value(&CONTRAST, contrast)),
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreferenceSource {
    system: PreferenceValues,
    overrides: PreferenceOverrides,
}

impl PreferenceSource {
    #[must_use]
    pub fn system(&self) -> &PreferenceValues {
        &self.system
    }

    pub fn set_system(&mut self, values: PreferenceValues) {
        self.system = values;
    }

    pub fn set_overrides(&mut self, overrides: PreferenceOverrides) {
        self.overrides = overrides;
    }

    #[must_use]
    pub fn values(&self) -> PreferenceValues {
        self.overrides.apply(&self.system)
    }
}

#[cfg(test)]
mod tests;
