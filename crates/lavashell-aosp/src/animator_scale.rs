// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::animation::PlaybackRateError;
use lavashell_core::platform::AnimationSpeed;
use std::ops::RangeInclusive;

// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/101d5c950b71344017d72112c759401185a88b80
const APPLIED_ANIMATOR_DURATION_SCALES: RangeInclusive<f64> = 0.0..=20.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct AnimatorScaleReading {
    pub(crate) animators_enabled: bool,
    pub(crate) duration_scale_setting: f32,
}

impl AnimatorScaleReading {
    pub(crate) fn animation_speed(self) -> Result<AnimationSpeed, PlaybackRateError> {
        if self.animators_enabled {
            AnimationSpeed::from_duration_scale(f64::from(self.duration_scale_setting).clamp(
                *APPLIED_ANIMATOR_DURATION_SCALES.start(),
                *APPLIED_ANIMATOR_DURATION_SCALES.end(),
            ))
        } else {
            Ok(AnimationSpeed::Off)
        }
    }
}
