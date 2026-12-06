// SPDX-License-Identifier: GPL-3.0-only
use crate::units::{DpPerSecond, NumberError, Positive};

// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/9e97a8eb58aa99eef967f991367655bc2e6b6f2e
const AOSP_MINIMUM_FLING_SPEED: DpPerSecond = DpPerSecond::new(50.0);
const AOSP_MAXIMUM_FLING_SPEED: DpPerSecond = DpPerSecond::new(8000.0);
const AOSP_SCROLL_FRICTION: f64 = 0.015;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "ScrollPhysicsFields")
)]
pub struct ScrollPhysics {
    minimum_fling_speed: Positive,
    maximum_fling_speed: Positive,
    friction: Positive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScrollPhysicsError {
    #[error("the slowest speed that flings must be finite and greater than zero")]
    MinimumFlingSpeed(#[source] NumberError),
    #[error("the fastest fling speed must be finite and greater than zero")]
    MaximumFlingSpeed(#[source] NumberError),
    #[error("the fastest fling speed is slower than the slowest speed that flings")]
    FlingSpeedsReversed,
    #[error("the scroll friction must be finite and greater than zero")]
    Friction(#[source] NumberError),
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "ScrollPhysics")]
struct ScrollPhysicsFields {
    minimum_fling_speed: f64,
    maximum_fling_speed: f64,
    friction: f64,
}

#[cfg(feature = "serde")]
impl TryFrom<ScrollPhysicsFields> for ScrollPhysics {
    type Error = ScrollPhysicsError;

    fn try_from(fields: ScrollPhysicsFields) -> Result<Self, ScrollPhysicsError> {
        Self::new(
            DpPerSecond::new(fields.minimum_fling_speed),
            DpPerSecond::new(fields.maximum_fling_speed),
            fields.friction,
        )
    }
}

impl ScrollPhysics {
    pub const AOSP_DEFAULT: Self = crate::constant!(Self::new(
        AOSP_MINIMUM_FLING_SPEED,
        AOSP_MAXIMUM_FLING_SPEED,
        AOSP_SCROLL_FRICTION
    ));

    pub const fn new(
        minimum_fling_speed: DpPerSecond,
        maximum_fling_speed: DpPerSecond,
        friction: f64,
    ) -> Result<Self, ScrollPhysicsError> {
        let minimum_fling_speed = match Positive::try_new(minimum_fling_speed.get()) {
            Ok(speed) => speed,
            Err(error) => return Err(ScrollPhysicsError::MinimumFlingSpeed(error)),
        };
        let maximum_fling_speed = match Positive::try_new(maximum_fling_speed.get()) {
            Ok(speed) => speed,
            Err(error) => return Err(ScrollPhysicsError::MaximumFlingSpeed(error)),
        };
        if maximum_fling_speed.get() < minimum_fling_speed.get() {
            return Err(ScrollPhysicsError::FlingSpeedsReversed);
        }
        match Positive::try_new(friction) {
            Ok(friction) => Ok(Self {
                minimum_fling_speed,
                maximum_fling_speed,
                friction,
            }),
            Err(error) => Err(ScrollPhysicsError::Friction(error)),
        }
    }

    pub(crate) fn fling_velocity(self, release: DpPerSecond) -> Option<DpPerSecond> {
        let speed = release.abs().get();
        let fastest = self.maximum_fling_speed.get();
        (speed > self.minimum_fling_speed.get() && release.is_finite())
            .then(|| DpPerSecond::new(release.get().clamp(-fastest, fastest)))
    }

    pub(crate) fn friction(self) -> Positive {
        self.friction
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestResult;

    fn physics() -> Result<ScrollPhysics, ScrollPhysicsError> {
        ScrollPhysics::new(DpPerSecond::new(50.0), DpPerSecond::new(8000.0), 0.015)
    }

    #[test]
    fn a_release_no_faster_than_the_slowest_fling_speed_does_not_fling() -> TestResult {
        let physics = physics()?;
        for speed in [0.0, 49.0, 50.0, -50.0] {
            assert_eq!(physics.fling_velocity(DpPerSecond::new(speed)), None);
        }
        Ok(())
    }

    #[test]
    fn a_fling_keeps_its_direction_and_is_no_faster_than_the_fastest_fling_speed() -> TestResult {
        let physics = physics()?;
        let flings = [
            (51.0, 51.0),
            (-3000.0, -3000.0),
            (9000.0, 8000.0),
            (-1e9, -8000.0),
        ];
        for (release, fling) in flings {
            assert_eq!(
                physics.fling_velocity(DpPerSecond::new(release)),
                Some(DpPerSecond::new(fling))
            );
        }
        assert_eq!(
            physics.fling_velocity(DpPerSecond::new(f64::INFINITY)),
            None
        );
        Ok(())
    }

    #[test]
    fn speeds_and_friction_must_be_finite_positive_and_in_order() {
        let new = |minimum, maximum, friction| {
            ScrollPhysics::new(
                DpPerSecond::new(minimum),
                DpPerSecond::new(maximum),
                friction,
            )
        };
        assert_eq!(
            new(0.0, 10.0, 0.01),
            Err(ScrollPhysicsError::MinimumFlingSpeed(
                NumberError::OutOfRange
            ))
        );
        assert_eq!(
            new(1.0, f64::NAN, 0.01),
            Err(ScrollPhysicsError::MaximumFlingSpeed(
                NumberError::NotFinite
            ))
        );
        assert_eq!(
            new(10.0, 1.0, 0.01),
            Err(ScrollPhysicsError::FlingSpeedsReversed)
        );
        assert_eq!(
            new(1.0, 10.0, -0.01),
            Err(ScrollPhysicsError::Friction(NumberError::Negative))
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn physics_read_back_and_reversed_fling_speeds_are_not_read() -> TestResult {
        let bytes = postcard::to_allocvec(&physics()?)?;
        assert_eq!(postcard::from_bytes::<ScrollPhysics>(&bytes)?, physics()?);
        let reversed = postcard::to_allocvec(&(8000.0_f64, 50.0_f64, 0.015_f64))?;
        assert!(postcard::from_bytes::<ScrollPhysics>(&reversed).is_err());
        Ok(())
    }
}
