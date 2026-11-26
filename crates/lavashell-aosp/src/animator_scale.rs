// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::animation::PlaybackRateError;
use lavashell_core::platform::AnimationSpeed;

// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/101d5c950b71344017d72112c759401185a88b80
const SMALLEST_APPLIED_DURATION_SCALE: f64 = 0.0;
const LARGEST_APPLIED_DURATION_SCALE: f64 = 20.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct AnimatorScaleReading {
    pub(crate) animators_enabled: bool,
    pub(crate) duration_scale_setting: f32,
}

#[derive(Debug, thiserror::Error)]
#[error("the animator duration scale {scale} gives no animation speed")]
pub struct UnusableDurationScale {
    pub(crate) scale: f64,
    #[source]
    pub(crate) source: PlaybackRateError,
}

impl AnimatorScaleReading {
    pub(crate) fn animation_speed(self) -> Result<AnimationSpeed, UnusableDurationScale> {
        if !self.animators_enabled {
            return Ok(AnimationSpeed::Off);
        }
        let scale = f64::from(self.duration_scale_setting).clamp(
            SMALLEST_APPLIED_DURATION_SCALE,
            LARGEST_APPLIED_DURATION_SCALE,
        );
        AnimationSpeed::from_duration_scale(scale)
            .map_err(|source| UnusableDurationScale { scale, source })
    }
}
