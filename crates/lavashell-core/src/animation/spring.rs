// SPDX-License-Identifier: GPL-3.0-only
use super::motion_scale::MotionScale;
use super::reach::Reach;
use super::{Vector, VectorSpace};
use crate::units::{Finite, NonNegative, NumberError, Positive};
use std::time::Duration;

const TICK: Duration = Duration::from_nanos(1);

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "SpringParts")
)]
pub struct Spring {
    frequency: NonNegative,
    damping: Positive,
    #[cfg_attr(feature = "serde", serde(skip_serializing))]
    regime: Regime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Regime {
    Under {
        one_minus_square: NonNegative,
    },
    Over {
        minus_one: NonNegative,
        plus_one: NonNegative,
    },
}

impl Regime {
    const fn of(damping: f64) -> Result<Self, NumberError> {
        if damping < 1.0 {
            match NonNegative::try_new(1.0 - damping * damping) {
                Ok(one_minus_square) => Ok(Self::Under { one_minus_square }),
                Err(error) => Err(error),
            }
        } else {
            match (
                NonNegative::try_new(damping - 1.0),
                NonNegative::try_new(damping + 1.0),
            ) {
                (Ok(minus_one), Ok(plus_one)) => Ok(Self::Over {
                    minus_one,
                    plus_one,
                }),
                (Err(error), _) | (_, Err(error)) => Err(error),
            }
        }
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "Spring")]
struct SpringParts {
    frequency: f64,
    damping: f64,
}

#[cfg(feature = "serde")]
impl TryFrom<SpringParts> for Spring {
    type Error = SpringError;

    fn try_from(SpringParts { frequency, damping }: SpringParts) -> Result<Self, SpringError> {
        Self::checked(frequency, damping)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpringError {
    #[error("the response of a spring must be longer than zero")]
    ZeroResponse,
    #[error("the damping ratio of a spring must be finite and positive")]
    Damping,
    #[error("the mass, stiffness and damping of a spring must be finite and positive")]
    Physical,
    #[error("the frequency and the damping of a spring are out of range")]
    OutOfRange,
}

impl Spring {
    pub const fn new(response: Duration, damping_ratio: f64) -> Result<Self, SpringError> {
        if response.is_zero() {
            return Err(SpringError::ZeroResponse);
        }
        if !damping_ratio.is_finite() || damping_ratio <= 0.0 {
            return Err(SpringError::Damping);
        }
        let frequency = std::f64::consts::TAU / response.as_secs_f64();
        Self::checked(frequency, damping_ratio)
    }

    pub fn physical(mass: f64, stiffness: f64, damping: f64) -> Result<Self, SpringError> {
        if ![mass, stiffness, damping]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
        {
            return Err(SpringError::Physical);
        }
        let frequency = stiffness.sqrt() / mass.sqrt();
        let ratio = (damping / mass.sqrt()) / (2.0 * stiffness.sqrt());
        Self::checked(frequency, ratio)
    }

    const fn checked(frequency: f64, damping: f64) -> Result<Self, SpringError> {
        match (
            NonNegative::try_new(frequency),
            Positive::try_new(damping),
            Regime::of(damping),
        ) {
            (Ok(checked_frequency), Ok(checked_damping), Ok(regime))
                if frequency > 0.0 && (frequency * damping).is_finite() =>
            {
                Ok(Self {
                    frequency: checked_frequency,
                    damping: checked_damping,
                    regime,
                })
            }
            _ => Err(SpringError::OutOfRange),
        }
    }

    #[must_use]
    pub fn sample<V: VectorSpace>(
        &self,
        displacement: &V,
        velocity: &V,
        seconds: Finite,
    ) -> (V, V) {
        MotionScale::sampled([displacement, velocity], |[displacement, velocity]| {
            self.motion(displacement, velocity, seconds)
        })
    }

    fn motion<V: VectorSpace>(&self, displacement: &V, velocity: &V, seconds: Finite) -> (V, V) {
        let t = NonNegative::clamped(seconds);
        match self.regime {
            Regime::Under { one_minus_square } => {
                self.underdamped(displacement, velocity, t, one_minus_square.sqrt())
            }
            Regime::Over {
                minus_one,
                plus_one,
            } => self.overdamped(
                displacement,
                velocity,
                t,
                minus_one.sqrt() * plus_one.sqrt(),
            ),
        }
    }

    fn settled<V: VectorSpace>(&self, position: &V, speed: &V, step: f64) -> bool {
        self.extent(position, speed) <= step
    }

    pub(crate) fn reach(&self, from: Vector<1>, to: Vector<1>, velocity: Vector<1>) -> Reach {
        let Vector([target]) = to;
        let amplitude = self.extent(&from.sub(&to), &velocity);
        Reach::around(target, Finite::saturated(amplitude))
    }

    fn extent<V: VectorSpace>(&self, position: &V, speed: &V) -> f64 {
        (position.max_abs().get()).hypot(speed.max_abs().get() / self.frequency.get())
    }

    fn underdamped<V: VectorSpace>(
        &self,
        displacement: &V,
        velocity: &V,
        t: NonNegative,
        damped_share: NonNegative,
    ) -> (V, V) {
        let damped_frequency = self.frequency * damped_share;
        let decay_rate = Finite::from(self.damping) * Finite::from(self.frequency);
        let drive = velocity.add(&displacement.scale(decay_rate));
        let turn = damped_frequency * t;
        let (sin, cos) = Finite::from(turn).sin_cos();
        let decay = (-decay_rate * Finite::from(t)).exp();
        let oscillation =
            (displacement.scale(cos)).add(&drive.scale(Finite::from(t) * cardinal_sine(turn, sin)));
        let speed = drive
            .scale(cos)
            .sub(&displacement.scale(Finite::from(damped_frequency) * sin))
            .sub(&oscillation.scale(decay_rate));
        (oscillation.scale(decay), speed.scale(decay))
    }

    fn overdamped<V: VectorSpace>(
        &self,
        displacement: &V,
        velocity: &V,
        t: NonNegative,
        root: NonNegative,
    ) -> (V, V) {
        let sum = self.damping + root;
        let frequency = Finite::from(self.frequency);
        let (slow_rate, fast_rate) = (frequency / sum, frequency * Finite::from(sum));
        let drive = velocity.add(&displacement.scale(slow_rate));
        let spread = crate::constant!(NonNegative::try_new(2.0)) * self.frequency * root * t;
        let t = Finite::from(t);
        let position = displacement
            .add(&drive.scale(t * saturation(spread)))
            .scale((-slow_rate * t).exp());
        let speed = position
            .scale(-slow_rate)
            .add(&drive.scale((-fast_rate * t).exp()));
        (position, speed)
    }

    pub(crate) fn rest<V: VectorSpace>(
        &self,
        from: &V,
        to: &V,
        velocity: &V,
        step: f64,
    ) -> Option<Duration> {
        let scale = MotionScale::of(&[from, to, velocity]);
        let displacement = scale.reduced(from).sub(&scale.reduced(to));
        let velocity = scale.reduced(velocity);
        self.first_time(|time| {
            let (position, speed) = self.motion(&displacement, &velocity, Finite::from(time));
            self.settled(&scale.restored(&position), &scale.restored(&speed), step)
        })
    }

    pub fn first_time(&self, done: impl Fn(Duration) -> bool) -> Option<Duration> {
        if done(Duration::ZERO) {
            return Some(Duration::ZERO);
        }
        let period =
            Duration::try_from_secs_f64(std::f64::consts::TAU / self.frequency.get()).ok()?;
        let (mut moving, mut resting) = (Duration::ZERO, period.max(TICK));
        while !done(resting) {
            moving = resting;
            resting = resting.checked_mul(2)?;
        }
        loop {
            let gap = resting.saturating_sub(moving);
            if gap <= TICK {
                return Some(resting);
            }
            let midpoint = moving + gap / 2;
            if done(midpoint) {
                resting = midpoint;
            } else {
                moving = midpoint;
            }
        }
    }
}

fn cardinal_sine(turn: NonNegative, sine: Finite) -> Finite {
    turn.positive().map_or(Finite::ONE, |turn| sine / turn)
}

fn saturation(spread: NonNegative) -> Finite {
    (spread.positive()).map_or(Finite::ONE, |spread| {
        -(-Finite::from(spread)).exp_m1() / spread
    })
}

#[macro_export]
macro_rules! spring {
    ($response:expr, $damping_ratio:expr $(,)?) => {
        $crate::constant!($crate::animation::Spring::new($response, $damping_ratio))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Vector;
    use crate::float_asserts::assert_f64_eq;
    use crate::test_error::{Required, TestResult};

    #[test]
    fn unit_mass_with_stiffness_100_and_damping_20_is_critically_damped() -> TestResult {
        let spring = Spring::physical(1.0, 100.0, 20.0)?;
        assert_f64_eq(spring.frequency.get(), 100.0_f64.sqrt());
        assert_f64_eq(spring.damping.get(), 1.0);
        Ok(())
    }

    #[test]
    fn a_spring_needs_a_response_a_damping_and_a_frequency_in_range() {
        let response = Duration::from_millis(400);
        assert_eq!(
            Spring::new(Duration::ZERO, 1.0),
            Err(SpringError::ZeroResponse)
        );
        for damping in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(Spring::new(response, damping), Err(SpringError::Damping));
        }
        assert_eq!(
            Spring::new(Duration::from_nanos(1), f64::MAX),
            Err(SpringError::OutOfRange)
        );
        assert_eq!(Spring::physical(1.0, 0.0, 1.0), Err(SpringError::Physical));
        assert_eq!(
            Spring::physical(f64::from_bits(1), f64::MAX, 1.0),
            Err(SpringError::OutOfRange)
        );
    }

    #[test]
    fn a_motion_rests_from_the_first_nanosecond_at_which_it_lies_within_the_step() -> TestResult {
        let spring = Spring::new(Duration::from_millis(400), 0.5)?;
        let still = Vector::try_new([0.0])?;
        let settled = |displacement: &Vector<1>, time: Duration| {
            let (position, speed) = spring.sample(displacement, &still, Finite::from(time));
            spring.settled(&position, &speed, 1.0)
        };
        let near = Vector::try_new([100.0])?;
        let rest = spring
            .rest(&near, &still, &still, 1.0)
            .required("rest time")?;
        assert!(settled(&near, rest));
        let before = rest.checked_sub(TICK).required("time before the rest")?;
        assert!(!settled(&near, before));
        let far = Vector::try_new([10_000.0])?;
        let far_rest = spring
            .rest(&far, &still, &still, 1.0)
            .required("rest time")?;
        assert!(far_rest > rest);
        Ok(())
    }

    #[test]
    fn the_first_time_is_found_to_the_nanosecond() -> TestResult {
        let spring = Spring::new(Duration::from_millis(400), 1.0)?;
        let time = Duration::from_nanos(1_234_567_891);
        assert_eq!(spring.first_time(|now| now >= time), Some(time));
        assert_eq!(spring.first_time(|_| true), Some(Duration::ZERO));
        assert_eq!(spring.first_time(|_| false), None);
        Ok(())
    }

    #[test]
    fn a_motion_without_displacement_and_velocity_is_done_at_once() -> TestResult {
        let spring = Spring::new(Duration::from_millis(400), 1.0)?;
        let still = Vector::try_new([0.0])?;
        let (position, speed) = spring.sample(&still, &still, Finite::ZERO);
        assert_eq!((position, speed), (still, still));
        assert!(spring.settled(&position, &speed, 0.0));
        assert_eq!(
            spring.rest(&still, &still, &still, 0.0),
            Some(Duration::ZERO)
        );
        Ok(())
    }

    #[test]
    fn a_motion_from_the_largest_distance_moves_before_it_rests() -> TestResult {
        let spring = Spring::new(Duration::from_millis(400), 0.5)?;
        let (far, still) = (Vector::try_new([f64::MAX])?, Vector::try_new([0.0])?);
        let rest = spring
            .rest(&far, &still, &still, 1.0)
            .required("rest time")?;
        assert!(rest > Duration::ZERO);
        let (position, speed) = spring.sample(&far, &still, Finite::try_new(0.1)?);
        assert!(position.0[0].get().abs() < f64::MAX, "{position:?}");
        assert!(speed.0[0].get() < 0.0, "{speed:?}");
        Ok(())
    }

    #[test]
    fn a_motion_started_by_velocity_alone_settles() -> TestResult {
        let spring = Spring::new(Duration::from_millis(400), 1.0)?;
        let (still, pushed) = (Vector::try_new([0.0])?, Vector::try_new([300.0])?);
        let rest = spring
            .rest(&still, &still, &pushed, 1.0)
            .required("rest time")?;
        assert!(rest > Duration::ZERO);
        let (position, speed) = spring.sample(&still, &pushed, Finite::from(rest));
        assert!(spring.settled(&position, &speed, 1.0));
        Ok(())
    }

    #[test]
    fn overdamped_motion_approaches_critical_motion_as_the_damping_approaches_critical()
    -> TestResult {
        let time = Finite::try_new(0.3)?;
        let (start, push) = (Vector::try_new([100.0])?, Vector::try_new([-40.0])?);
        let motion = |damping: f64| -> Result<_, SpringError> {
            let spring = Spring::new(Duration::from_millis(400), damping)?;
            Ok(spring.sample(&start, &push, time))
        };
        let (critical, critical_speed) = motion(1.0)?;
        let gaps = [1e-6, 1e-9, 1e-12]
            .into_iter()
            .map(|excess| {
                let (position, speed) = motion(1.0 + excess)?;
                Ok((position.0[0].get() - critical.0[0].get()).abs()
                    + (speed.0[0].get() - critical_speed.0[0].get()).abs())
            })
            .collect::<Result<Vec<f64>, SpringError>>()?;
        assert!(
            gaps.is_sorted_by(|wider, narrower| narrower < wider),
            "{gaps:?}"
        );
        Ok(())
    }

    #[test]
    fn a_heavily_overdamped_motion_follows_its_slow_decay() -> TestResult {
        let spring = Spring::new(Duration::from_millis(400), 1000.0)?;
        let damping = spring.damping.get();
        let root = (damping - 1.0).sqrt() * (damping + 1.0).sqrt();
        let slow_rate = spring.frequency.get() / (damping + root);
        let (position, speed) = spring.sample(
            &Vector::try_new([1.0])?,
            &Vector::try_new([0.0])?,
            Finite::from(2),
        );
        assert_f64_eq(speed.0[0].get() / position.0[0].get(), -slow_rate);
        Ok(())
    }

    #[test]
    fn an_overdamped_motion_whose_fast_rate_overflows_starts_where_it_is() -> TestResult {
        let spring = Spring::checked(1e308, 1.5)?;
        let (position, speed) = spring.sample(
            &Vector::try_new([1.0])?,
            &Vector::try_new([0.0])?,
            Finite::ZERO,
        );
        assert_eq!(
            (position, speed),
            (Vector::try_new([1.0])?, Vector::try_new([0.0])?)
        );
        Ok(())
    }
}
