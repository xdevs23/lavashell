// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::{TestError, TestResult};
use crate::units::{Dp, Finite};
use std::time::Duration;

const PLAYED: Duration = Duration::from_secs(4);
const STEP: Duration = Duration::from_millis(1);

fn assert_reach_holds_every_position(playing: &Playing<Dp>) {
    let reach = playing.reach();
    let [low, high] = [reach.low, reach.high].map(|end| Dp::new(end.get()));
    let mut now = Duration::ZERO;
    while now <= PLAYED {
        let position = playing.at(now);
        assert!(
            low <= position && position <= high,
            "{position:?} at {now:?} lies outside {reach:?}"
        );
        now += STEP;
    }
}

fn target(
    from: f64,
    to: f64,
    velocity: f64,
    spec: impl Into<MotionSpec>,
) -> Result<Playing<Dp>, TestError> {
    let program = Program::target(
        Vector::try_new([from])?,
        Vector::try_new([to])?,
        Vector::try_new([velocity])?,
        spec.into(),
        0.01,
    )?;
    Ok(Playing::new(
        Dp::new(to),
        program,
        Timing::from_start(Duration::ZERO),
    )?)
}

fn targeted(from: f64, to: f64, velocity: f64, spec: impl Into<MotionSpec>) -> TestResult {
    assert_reach_holds_every_position(&target(from, to, velocity, spec)?);
    Ok(())
}

#[test]
fn a_spring_reaches_no_farther_than_its_energy_carries_it() -> TestResult {
    for damping in [0.05, 0.3, 0.9, 1.0, 2.5] {
        let spring = Spring::new(Duration::from_millis(500), damping)?;
        for velocity in [-4000.0, -600.0, 600.0, 4000.0] {
            targeted(0.0, 380.0, velocity, spring)?;
        }
        if damping < 1.0 {
            targeted(0.0, 380.0, 0.0, spring)?;
        }
    }
    Ok(())
}

#[test]
fn a_tween_reaches_no_farther_than_its_curve_and_its_end_velocities_carry_it() -> TestResult {
    let curves = [
        Easing::Linear,
        Easing::QuartOut,
        Easing::Smoother,
        Easing::cubic_bezier(0.3, 1.8, 0.6, 1.6)?,
        Easing::cubic_bezier(0.4, -0.9, 0.7, -0.4)?,
    ];
    for easing in curves {
        let tween = Tween::new(Duration::from_millis(300)).easing(easing);
        for velocity in [-5000.0, 5000.0] {
            targeted(0.0, 380.0, velocity, tween)?;
        }
    }
    targeted(
        0.0,
        380.0,
        0.0,
        Tween::new(Duration::from_millis(300)).easing(Easing::QuartOut),
    )?;
    let overshooting = Easing::cubic_bezier(0.3, 1.8, 0.6, 1.6)?;
    let plain = Tween::new(Duration::from_millis(300)).easing(overshooting);
    targeted(0.0, 380.0, 0.0, plain.preserve_velocity(false))
}

#[test]
fn keyframes_reach_no_farther_than_their_curves_and_tangents_carry_them() -> TestResult {
    let frames = Keyframes::new([
        Keyframe::new(Duration::ZERO, Dp::new(0.0))
            .easing(Easing::cubic_bezier(0.3, 1.8, 0.6, 1.6)?),
        Keyframe::new(Duration::from_millis(300), Dp::new(200.0))
            .tangent(Vector::try_new([-3000.0])?),
        Keyframe::new(Duration::from_millis(700), Dp::new(120.0))
            .tangent(Vector::try_new([2500.0])?),
        Keyframe::new(Duration::from_millis(900), Dp::new(150.0)),
    ])?;
    let playing = Playing::new(
        Dp::new(150.0),
        Program::Frames {
            frames,
            playback: Playback::default(),
        },
        Timing::from_start(Duration::ZERO),
    )?;
    assert_reach_holds_every_position(&playing);
    Ok(())
}

#[test]
fn a_motion_that_stays_between_its_ends_reaches_exactly_its_ends() -> TestResult {
    let linear = Tween::new(Duration::from_millis(300))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    let [start, end] = [0.0, 380.0].map(Finite::try_new);
    let ends = (start?, end?);
    let between = target(0.0, 380.0, 90.0, linear)?.reach();
    assert_eq!((between.low, between.high), ends);
    let instant = target(0.0, 380.0, 90.0, MotionSpec::Instant)?.reach();
    assert_eq!((instant.low, instant.high), (ends.1, ends.1));
    Ok(())
}
