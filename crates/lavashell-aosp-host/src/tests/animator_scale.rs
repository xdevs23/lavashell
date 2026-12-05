// SPDX-License-Identifier: GPL-3.0-only
use crate::animator_scale::{AnimatorScaleReading, UnusableDurationScale};
use lavashell_core::animation::{PlaybackRate, PlaybackRateError};
use lavashell_core::platform::AnimationSpeed;

fn speed_with_animators_enabled(
    duration_scale_setting: f32,
) -> Result<AnimationSpeed, UnusableDurationScale> {
    AnimatorScaleReading {
        animators_enabled: true,
        duration_scale_setting,
    }
    .animation_speed()
}

#[test]
fn a_duration_scale_setting_within_the_applied_scales_sets_the_speed_as_it_is()
-> Result<(), PlaybackRateError> {
    assert_eq!(
        speed_with_animators_enabled(4.0).ok(),
        Some(AnimationSpeed::Rate(PlaybackRate::try_new(0.25)?))
    );
    Ok(())
}

#[test]
fn a_negative_duration_scale_setting_turns_animations_off() {
    assert_eq!(
        speed_with_animators_enabled(-1.0).ok(),
        Some(AnimationSpeed::Off)
    );
}

#[test]
fn a_duration_scale_setting_above_twenty_plays_as_slowly_as_twenty() -> Result<(), PlaybackRateError>
{
    assert_eq!(
        speed_with_animators_enabled(25.0).ok(),
        Some(AnimationSpeed::Rate(PlaybackRate::try_new(0.05)?))
    );
    Ok(())
}

#[test]
fn an_unknown_duration_scale_setting_gives_no_speed() {
    assert!(matches!(
        speed_with_animators_enabled(f32::NAN),
        Err(UnusableDurationScale {
            scale,
            source: PlaybackRateError::NotFinite,
        }) if scale.is_nan()
    ));
}

#[test]
fn animators_the_platform_turned_off_turn_animations_off_whatever_the_setting() {
    let reading = AnimatorScaleReading {
        animators_enabled: false,
        duration_scale_setting: 1.0,
    };
    assert_eq!(reading.animation_speed().ok(), Some(AnimationSpeed::Off));
}
