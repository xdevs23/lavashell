// SPDX-License-Identifier: GPL-3.0-only
use super::path::{ScrollMotion, ScrollMotionError, ScrollPath};
use crate::animation::{CubicBezier, Easing};
use crate::platform::ScrollPhysics;
use crate::units::{BASELINE_DPI, Dp, DpPerSecond, Positive, Px};

// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/abb147108cac6eb42840772fedf1e2ccf7c8db59
const INFLEXION: f64 = 0.35;
const START_TENSION: f64 = 0.5;
const END_TENSION: f64 = 1.0;
const STANDARD_GRAVITY: f64 = 9.806_65;
const INCHES_PER_METRE: f64 = 39.37;
const LOOK_AND_FEEL: f64 = 0.84;
pub(crate) const EDGE_GRAVITY: Px = Px::new(2000.0);

const PHYSICAL_COEFFICIENT: f64 =
    STANDARD_GRAVITY * INCHES_PER_METRE * BASELINE_DPI * LOOK_AND_FEEL;
const SPLINE: CubicBezier = crate::constant!(CubicBezier::checked(
    START_TENSION * INFLEXION,
    START_TENSION,
    1.0 - END_TENSION * (1.0 - INFLEXION),
    1.0
));
const BALLISTIC: Easing = crate::cubic_bezier!(1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0);
const SPRING_BACK: Easing = Easing::Smooth;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kinetics {
    physics: ScrollPhysics,
    gravity: Positive,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds {
    pub low: Dp,
    pub high: Dp,
    pub bounce_limit: Dp,
}

struct Spline {
    distance: f64,
    seconds: f64,
}

impl Kinetics {
    pub fn new(physics: ScrollPhysics, gravity: Dp) -> Option<Self> {
        let gravity = Positive::try_new(gravity.get()).ok()?;
        Some(Self { physics, gravity })
    }

    pub fn fling(
        self,
        start: Dp,
        release: DpPerSecond,
        bounds: Bounds,
    ) -> Option<Result<ScrollMotion, ScrollMotionError>> {
        let velocity = self.physics.fling_velocity(release)?;
        Some(self.carry(start, velocity, bounds))
    }

    pub fn carry(
        self,
        start: Dp,
        velocity: DpPerSecond,
        bounds: Bounds,
    ) -> Result<ScrollMotion, ScrollMotionError> {
        if velocity == DpPerSecond::ZERO {
            return Ok(ScrollMotion::Rest(start));
        }
        self.fling_path(start, velocity, bounds)
            .and_then(ScrollPath::motion)
    }

    fn fling_path(
        self,
        start: Dp,
        velocity: DpPerSecond,
        bounds: Bounds,
    ) -> Result<ScrollPath, ScrollMotionError> {
        let direction = velocity.get().signum();
        let speed = velocity.abs().get();
        let Spline { distance, seconds } = self.spline(speed)?;
        let path = ScrollPath::starting_at(start);
        let edge = if direction > 0.0 {
            bounds.high
        } else {
            bounds.low
        };
        let room = ((edge - start) * direction).get();
        if room >= distance {
            return path.then(
                start + Dp::new(distance * direction),
                seconds,
                Easing::CubicBezier(SPLINE),
            );
        }
        let progress = Positive::try_new(room / distance).ok();
        let cut = progress
            .map(|progress| SPLINE.until_progress(progress))
            .transpose()
            .map_err(ScrollMotionError::EdgeCurve)?
            .flatten();
        let (path, edge_speed) = match cut {
            Some(cut) => (
                path.then(edge, seconds * cut.time.get(), cut.easing)?,
                distance / seconds * cut.slope.get(),
            ),
            None => (path, speed),
        };
        self.bounce(
            path,
            edge,
            DpPerSecond::new(edge_speed * direction),
            bounds.bounce_limit,
        )
    }

    fn spline(self, speed: f64) -> Result<Spline, ScrollMotionError> {
        let deceleration_rate = 0.78_f64.ln() / 0.9_f64.ln();
        let coefficient = self.physics.friction().get() * PHYSICAL_COEFFICIENT;
        let deceleration = (INFLEXION * speed / coefficient).ln();
        let distance =
            coefficient * (deceleration_rate / (deceleration_rate - 1.0) * deceleration).exp();
        let seconds = (deceleration / (deceleration_rate - 1.0)).exp();
        let [distance, seconds] = [distance, seconds]
            .map(|value| Positive::try_new(value).map_err(ScrollMotionError::OutOfRange));
        Ok(Spline {
            distance: distance?.get(),
            seconds: seconds?.get(),
        })
    }

    fn bounce(
        self,
        path: ScrollPath,
        edge: Dp,
        velocity: DpPerSecond,
        limit: Dp,
    ) -> Result<ScrollPath, ScrollMotionError> {
        let square = velocity.get() * velocity.get();
        let reach = (square / (2.0 * self.gravity.get())).min(limit.get());
        if reach.is_nan() || reach <= 0.0 {
            return Ok(path);
        }
        let deceleration = square / (2.0 * reach);
        let peak = edge + Dp::new(reach * velocity.get().signum());
        path.then(peak, velocity.abs().get() / deceleration, BALLISTIC)
            .and_then(|path| self.spring_back(path, peak, edge))
    }

    fn spring_back(
        self,
        path: ScrollPath,
        from: Dp,
        to: Dp,
    ) -> Result<ScrollPath, ScrollMotionError> {
        let seconds = (2.0 * (from - to).abs().get() / self.gravity.get()).sqrt();
        path.then(to, seconds, SPRING_BACK)
    }

    pub fn settle(self, from: Dp, to: Dp) -> Result<ScrollMotion, ScrollMotionError> {
        self.spring_back(ScrollPath::starting_at(from), from, to)
            .and_then(ScrollPath::motion)
    }
}

impl Bounds {
    pub fn up_to(high: Dp, viewport: Dp) -> Self {
        Self {
            low: Dp::ZERO,
            high,
            // https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/184933fb8288bb081e863a5883702ee49fe7d46c
            bounce_limit: viewport / 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Keyframes;
    use crate::float_asserts::assert_f64_within;
    use crate::test_error::{TestError, TestResult};
    use crate::units::DpExt;
    use std::time::Duration;

    const NANOSECOND_ROUNDING: f64 = 1e-3;
    const LONGEST_MILLISECOND_STEP: f64 = 1.5;

    fn kinetics() -> Result<Kinetics, TestError> {
        let physics = ScrollPhysics::new(DpPerSecond::new(50.0), DpPerSecond::new(8000.0), 0.015)?;
        Kinetics::new(physics, 2000.dp()).ok_or(TestError::Absent("positive gravity"))
    }

    fn open(high: Dp, bounce_limit: Dp) -> Bounds {
        Bounds {
            low: Dp::ZERO,
            high,
            bounce_limit,
        }
    }

    fn played(
        motion: Option<Result<ScrollMotion, ScrollMotionError>>,
    ) -> Result<Keyframes<Dp>, TestError> {
        match motion.ok_or(TestError::Absent("a fling"))?? {
            ScrollMotion::Play(frames) => Ok(*frames),
            ScrollMotion::Rest(_) => Err(TestError::Absent("a fling that moves")),
        }
    }

    fn at(frames: &Keyframes<Dp>, seconds: f64) -> (f64, f64) {
        let (_frame, trajectory) = frames.sample(Duration::from_secs_f64(seconds));
        let ([position], [velocity]) = (trajectory.position.get(), trajectory.velocity.get());
        (position, velocity)
    }

    fn samples(frames: &Keyframes<Dp>) -> Result<Vec<(f64, f64)>, TestError> {
        let millis = u64::try_from(frames.duration().as_millis())?;
        Ok((0..=millis)
            .map(|step| at(frames, Duration::from_millis(step).as_secs_f64()))
            .collect())
    }

    #[test]
    fn a_fling_leaves_at_the_release_velocity_and_slows_to_rest_along_the_spline() -> TestResult {
        let frames = played(kinetics()?.fling(
            Dp::ZERO,
            DpPerSecond::new(1000.0),
            open(10_000.dp(), 50.dp()),
        ))?;
        assert_f64_within(
            frames.duration().as_secs_f64(),
            0.555_181_775,
            NANOSECOND_ROUNDING,
        );
        assert_f64_within(frames.last().get(), 194.313_621, NANOSECOND_ROUNDING);
        assert_f64_within(at(&frames, 0.0).1, 1000.0, NANOSECOND_ROUNDING);
        let samples = samples(&frames)?;
        assert!(
            samples
                .windows(2)
                .all(|pair| pair[1].0 >= pair[0].0 && pair[1].1 <= pair[0].1)
        );
        Ok(())
    }

    #[test]
    fn a_faster_release_flings_further_and_for_longer_up_to_the_fastest_fling() -> TestResult {
        let kinetics = kinetics()?;
        let below = Bounds {
            low: -100_000.dp(),
            high: Dp::ZERO,
            bounce_limit: Dp::ZERO,
        };
        let fling = |speed: f64| played(kinetics.fling(Dp::ZERO, DpPerSecond::new(-speed), below));
        let [slow, fast, fastest, beyond] = [500.0, 3000.0, 8000.0, 20_000.0].map(fling);
        let (slow, fast, fastest, beyond) = (slow?, fast?, fastest?, beyond?);
        assert!(fast.last().get() < slow.last().get() && fast.duration() > slow.duration());
        assert!(fastest.last().get() < fast.last().get());
        assert!(beyond == fastest);
        Ok(())
    }

    #[test]
    fn a_release_no_faster_than_the_slowest_fling_does_not_fling() -> TestResult {
        let kinetics = kinetics()?;
        assert!(
            kinetics
                .fling(Dp::ZERO, DpPerSecond::new(50.0), open(1000.dp(), 50.dp()))
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn a_fling_cut_at_the_edge_carries_its_speed_into_a_bounce_back_to_the_edge() -> TestResult {
        let frames = played(kinetics()?.fling(
            Dp::ZERO,
            DpPerSecond::new(1000.0),
            open(100.dp(), 500.dp()),
        ))?;
        let (edge, speed) = at(&frames, 0.116_618_523);
        assert_f64_within(edge, 100.0, NANOSECOND_ROUNDING);
        assert_f64_within(speed, 646.181_366, NANOSECOND_ROUNDING);
        let samples = samples(&frames)?;
        let peak = samples
            .iter()
            .map(|(position, _)| *position)
            .fold(f64::MIN, f64::max);
        assert_f64_within(peak, 100.0 + 104.387_589, NANOSECOND_ROUNDING);
        assert!(
            samples
                .windows(2)
                .all(|pair| (pair[1].0 - pair[0].0).abs() <= LONGEST_MILLISECOND_STEP)
        );
        assert_f64_within(
            frames.duration().as_secs_f64(),
            0.762_799_889,
            NANOSECOND_ROUNDING,
        );
        assert_eq!(*frames.last(), 100.dp());
        Ok(())
    }

    #[test]
    fn a_bounce_turns_back_at_the_bounce_limit() -> TestResult {
        let frames =
            played(kinetics()?.fling(Dp::ZERO, DpPerSecond::new(1000.0), open(100.dp(), 10.dp())))?;
        let peak = samples(&frames)?
            .iter()
            .map(|(position, _)| *position)
            .fold(f64::MIN, f64::max);
        assert_f64_within(peak, 110.0, NANOSECOND_ROUNDING);
        assert_f64_within(
            frames.duration().as_secs_f64(),
            0.247_569_586,
            NANOSECOND_ROUNDING,
        );
        Ok(())
    }

    #[test]
    fn a_fling_outward_from_the_edge_bounces_at_once_at_the_release_speed() -> TestResult {
        let frames = played(kinetics()?.fling(
            100.dp(),
            DpPerSecond::new(1000.0),
            open(100.dp(), 500.dp()),
        ))?;
        assert_f64_within(at(&frames, 0.0).1, 1000.0, NANOSECOND_ROUNDING);
        assert_f64_within(at(&frames, 0.5).0, 350.0, NANOSECOND_ROUNDING);
        assert_eq!(*frames.last(), 100.dp());
        Ok(())
    }

    #[test]
    fn settling_springs_back_to_the_edge_in_the_time_gravity_takes() -> TestResult {
        let frames = match kinetics()?.settle(130.dp(), 100.dp())? {
            ScrollMotion::Play(frames) => *frames,
            ScrollMotion::Rest(_) => return Err(TestError::Absent("a settling motion")),
        };
        let seconds = (2.0_f64 * 30.0 / 2000.0).sqrt();
        assert_f64_within(
            frames.duration().as_secs_f64(),
            seconds,
            NANOSECOND_ROUNDING,
        );
        assert_f64_within(at(&frames, seconds / 2.0).0, 115.0, NANOSECOND_ROUNDING);
        assert_eq!(*frames.last(), 100.dp());
        Ok(())
    }
}
