// SPDX-License-Identifier: GPL-3.0-only
use crate::animation::{PlaybackRate, PlaybackRateError};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationSpeed {
    Off,
    Rate(PlaybackRate),
}

impl AnimationSpeed {
    pub fn from_duration_scale(scale: f64) -> Result<Self, PlaybackRateError> {
        if scale == 0.0 {
            Ok(Self::Off)
        } else {
            PlaybackRate::try_new(scale.recip()).map(Self::Rate)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestResult;

    #[test]
    fn a_duration_scale_of_zero_turns_animations_off() {
        assert_eq!(
            AnimationSpeed::from_duration_scale(0.0),
            Ok(AnimationSpeed::Off)
        );
    }

    #[test]
    fn the_speed_is_the_inverse_of_a_positive_duration_scale() -> TestResult {
        assert_eq!(
            AnimationSpeed::from_duration_scale(2.0)?,
            AnimationSpeed::Rate(PlaybackRate::try_new(0.5)?)
        );
        assert_eq!(
            AnimationSpeed::from_duration_scale(0.5)?,
            AnimationSpeed::Rate(PlaybackRate::try_new(2.0)?)
        );
        Ok(())
    }

    #[test]
    fn a_negative_or_unknown_duration_scale_gives_no_speed() {
        assert_eq!(
            AnimationSpeed::from_duration_scale(-1.0),
            Err(PlaybackRateError::NotPositive)
        );
        assert_eq!(
            AnimationSpeed::from_duration_scale(f64::NAN),
            Err(PlaybackRateError::NotFinite)
        );
    }
}
