// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{
    float_asserts::{assert_f64_eq, require_closing_with_step},
    geometry::*,
    output::finest_step,
    reactive::{Phase, Scope},
    test_error::{Required, TestError, TestResult},
    units::{Dp, DpExt, Finite, NumberError},
};
use lavashell_enum_values::FlagSet;
use std::time::Duration;

pub(super) fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn absolute_spring_sampling_is_independent_of_frame_rate_and_skipped_frames() -> TestResult {
    for ratio in [0.15, 0.85, 1.0, 1.00001, 1.7, 8.0] {
        let spring = Spring::new(ms(460), ratio)?;
        let run = |times: &[u64]| -> Result<(f64, f64), TestError> {
            let motion = Motion::default();
            let a = motion.animation(0.0_f64)?;
            a.animate_to_with_velocity(720.0, Vector::try_new([93.0])?, spring)?;
            for time in times {
                motion.advance(ms(*time));
            }
            Ok((a.get(), a.velocity().0[0].get()))
        };
        let fixed = run(&(0..=720).step_by(8).collect::<Vec<_>>())?;
        let jittered = run(&[0, 7, 14, 31, 36, 72, 90, 101, 440, 443, 598, 720])?;
        assert_f64_eq(fixed.0, jittered.0);
        assert_f64_eq(fixed.1, jittered.1);
    }
    Ok(())
}

#[test]
fn a_running_spring_ends_where_the_device_pixel_of_its_view_shows_no_change() -> TestResult {
    let spring = Spring::new(ms(400), 1.0)?;
    let rest = |pixel_at_start: Dp, pixel: Dp| -> Result<Duration, TestError> {
        let motion = Motion::default();
        let a = motion.animation(Dp::ZERO)?;
        motion.set_device_pixel(pixel_at_start);
        a.animate_to(100.dp(), spring)?;
        motion.set_device_pixel(pixel);
        motion.next_rest().required("rest time")
    };
    let (coarse, fine) = (1.dp(), 0.25.dp());
    assert_eq!(rest(coarse, fine)?, rest(fine, fine)?);
    assert!(rest(coarse, coarse)? < rest(fine, fine)?);
    Ok(())
}

#[test]
fn a_retarget_by_less_than_a_device_pixel_ends_at_once() -> TestResult {
    let motion = Motion::default();
    let a = motion.animation(Dp::ZERO)?;
    motion.set_device_pixel(1.dp());
    a.animate_to(1e-9.dp(), Spring::new(ms(400), 1.0)?)?;
    assert!(!motion.is_active());
    assert_eq!(a.get(), 1e-9.dp());
    Ok(())
}

#[test]
fn spring_and_tween_retarget_without_position_or_velocity_discontinuity() -> TestResult {
    for spec in [
        MotionSpec::Spring(Spring::new(ms(450), 0.85)?),
        Tween::new(ms(500))
            .easing(Easing::cubic_bezier(0.16, 1.0, 0.3, 1.0)?)
            .into(),
    ] {
        let motion = Motion::default();
        let a = motion.animation(0.0_f64)?;
        a.animate_to(100.0, spec)?;
        motion.advance(ms(120));
        let value = a.get();
        let velocity = a.velocity().0[0].get();
        a.animate_to(-80.0, spec)?;
        motion.advance(ms(120));
        assert_f64_eq(a.get(), value);
        assert_f64_eq(a.velocity().0[0].get(), velocity);
        motion.advance(ms(121));
        assert!(a.get().is_finite());
        motion.advance(ms(10_000));
        assert_f64_eq(a.get(), -80.0);
        assert!(!a.is_running());
    }
    Ok(())
}

#[test]
fn analytic_velocity_matches_the_derivative_in_all_damping_regimes() -> TestResult {
    for damping in [0.2, 0.9, 1.0, 1.00001, 2.0, 20.0] {
        let spring = Spring::new(ms(400), damping)?;
        let x = Vector::try_new([120.0])?;
        let v = Vector::try_new([-37.0])?;
        let time = Finite::try_new(0.087)?;
        let position_at = |seconds: Finite| spring.sample(&x, &v, seconds).0.0[0].get();
        let (_position_is_not_compared, Vector([speed])) = spring.sample(&x, &v, time);
        require_closing_with_step(2.0, |step| {
            let step = Finite::from(step);
            let slope = (position_at(time + step) - position_at(time - step)) / (2 * step).get();
            Ok((slope - speed.get()).abs())
        })
        .map_err(|failure| TestError::SpringDamping {
            damping,
            source: Box::new(failure),
        })?;
    }
    Ok(())
}

#[test]
fn bezier_inversion_matches_known_curve() -> TestResult {
    let identity = Easing::cubic_bezier(0.0, 0.0, 1.0, 1.0)?;
    for i in 0..=1000 {
        let x = Finite::try_new(f64::from(i) / 1000.0)?;
        assert!(
            (identity.sample(x).0.get() - x.get()).abs() <= finest_step() / 2.0,
            "{x:?}"
        );
    }
    assert!(Easing::cubic_bezier(-1.0, 0.0, 1.0, 1.0).is_err());
    Ok(())
}

fn frames() -> Result<Keyframes<f64>, KeyframesError> {
    Keyframes::new([Keyframe::new(ms(0), 0.0), Keyframe::new(ms(1000), 100.0)])
}

#[test]
fn pause_seek_resume_and_reverse_playback_keep_the_shared_clock_unchanged() -> TestResult {
    let motion = Motion::default();
    let a = motion.animation(0.0)?;
    a.play(
        frames()?,
        Playback {
            repeat: Repeat::Forever,
            direction: Direction::Alternate,
        },
    );
    motion.advance(ms(250));
    let first = a.get();
    a.pause();
    motion.advance(ms(700));
    assert_f64_eq(a.get(), first);
    assert!(!motion.is_active());
    a.seek(ms(750));
    assert_f64_eq(a.get(), 84.375);
    assert_eq!(motion.now(), ms(700));
    a.resume();
    motion.advance(ms(950));
    assert_f64_eq(a.get(), 100.0);
    motion.advance(ms(1450));
    assert_f64_eq(a.get(), 50.0);
    a.seek(ms(3000));
    assert_f64_eq(a.get(), 100.0);
    assert_eq!(motion.now(), ms(1450));
    motion.advance(ms(1700));
    assert_f64_eq(a.get(), 84.375);
    Ok(())
}

#[test]
fn timeline_completes_at_the_correct_alternating_endpoint_and_can_be_sought_again() -> TestResult {
    let motion = Motion::default();
    let a = motion.animation(0.0)?;
    a.play(
        frames()?,
        Playback {
            repeat: Repeat::Count(2),
            direction: Direction::Alternate,
        },
    );
    motion.advance(ms(2100));
    assert_f64_eq(a.get(), 0.0);
    assert_f64_eq(a.target(), 0.0);
    assert_eq!(a.elapsed(), ms(2000));
    assert!(!motion.is_active());
    a.seek(ms(500));
    assert_f64_eq(a.get(), 50.0);
    assert!(motion.is_active());
    Ok(())
}

#[test]
fn completed_playback_freezes_time_and_retargeting_uses_its_actual_endpoint() -> TestResult {
    let host = Motion::default();
    let a = host.animation(0.0_f64)?;
    a.play(
        frames()?,
        Playback {
            repeat: Repeat::Count(2),
            direction: Direction::Alternate,
        },
    );
    host.advance(ms(4000));
    assert_eq!(a.elapsed(), ms(2000));
    assert!(a.is_finished());
    a.animate_to(100.0, Tween::new(ms(500)))?;
    host.advance(ms(4250));
    assert_f64_eq(a.get(), 50.0);
    host.advance(ms(6000));
    assert_eq!(a.elapsed(), ms(500));
    a.seek(ms(250));
    assert_f64_eq(a.get(), 50.0);
    a.snap(25.0)?;
    assert_eq!(a.elapsed(), Duration::ZERO);
    a.seek(ms(250));
    assert_f64_eq(a.get(), 25.0);
    assert!(a.is_finished());
    Ok(())
}

#[test]
fn playback_status_invalidates_its_consumer_even_without_a_value_change() -> TestResult {
    let scope = Scope::default();
    let a = Animation::new(0.0_f64)?;
    assert!(scope.track(Phase::Composition, || a.is_finished()));
    a.animate_to(100.0, Spring::new(ms(450), 0.85)?)?;
    assert_f64_eq(a.get(), 0.0);
    assert!(scope.dirty().contains(Phase::Composition));
    assert!(scope.track(Phase::Composition, || a.is_running()));
    a.pause();
    assert!(!a.is_running());
    assert!(scope.dirty().contains(Phase::Composition));
    a.resume();
    assert!(a.is_running());
    Ok(())
}

#[test]
fn hermite_keyframes_preserve_explicit_tangents_at_internal_boundaries() -> TestResult {
    let frames: Keyframes<f64> = Keyframes::new([
        Keyframe::new(ms(0), 0.0).tangent(Vector::try_new([0.0])?),
        Keyframe::new(ms(1000), 100.0).tangent(Vector::try_new([20.0])?),
        Keyframe::new(ms(2000), 150.0).tangent(Vector::try_new([0.0])?),
    ])?;
    let velocity = |nanos: u64| frames.sample(Duration::from_nanos(nanos)).1.velocity.0[0].get();
    assert_f64_eq(velocity(1_000_000_000), 20.0);
    let (before, after) = (velocity(999_999_999), velocity(1_000_000_001));
    let within = (velocity(999_999_998) - before).abs() + (velocity(1_000_000_002) - after).abs();
    assert!((after - before).abs() <= within, "{before} and {after}");
    Ok(())
}

#[test]
fn reactive_sampling_invalidates_only_the_phase_that_read_the_animation() -> TestResult {
    let scope = Scope::default();
    let motion = Motion::default();
    let a = motion.animation(0.0_f64)?;
    assert_f64_eq(scope.track(Phase::Paint, || a.get()), 0.0);
    a.animate_to(1.0, Spring::new(ms(450), 0.85)?)?;
    motion.advance(ms(8));
    assert!(scope.dirty().contains(Phase::Paint));
    assert!(!scope.dirty().contains(Phase::Composition));
    assert!(!scope.dirty().contains(Phase::Layout));
    drop(a);
    motion.advance(ms(16));
    assert!(!motion.is_active());
    Ok(())
}

#[test]
fn tween_delay_zero_duration_and_cancel_have_defined_endpoints() -> TestResult {
    let motion = Motion::default();
    let a = motion.animation(0.0)?;
    a.animate_to(10.0, Tween::new(Duration::ZERO).delay(ms(50)))?;
    motion.advance(ms(49));
    assert_f64_eq(a.get(), 0.0);
    motion.advance(ms(50));
    assert_f64_eq(a.get(), 10.0);
    a.animate_to(100.0, Spring::new(ms(450), 0.85)?)?;
    motion.advance(ms(80));
    let value = a.get();
    a.stop()?;
    motion.advance(ms(1000));
    assert_f64_eq(a.get(), value);
    assert!(!a.is_running());
    Ok(())
}

#[test]
fn playback_rate_preserves_position_pause_and_world_velocity() -> TestResult {
    let motion = Motion::default();
    let a = motion.animation(0.0_f64)?;
    a.play(frames()?, Playback::default());
    motion.advance(ms(250));
    let position = a.get();
    let speed = a.velocity().0[0].get();
    a.playback_rate(2.0)?;
    assert_f64_eq(a.get(), position);
    assert_f64_eq(a.velocity().0[0].get(), 2.0 * speed);
    motion.advance(ms(375));
    assert_f64_eq(a.get(), 50.0);
    a.pause();
    a.playback_rate(0.5)?;
    motion.advance(ms(900));
    assert_f64_eq(a.get(), 50.0);
    a.resume();
    motion.advance(ms(1400));
    assert_f64_eq(a.get(), 84.375);
    a.animate_to_with_velocity(0.0, Vector::try_new([37.0])?, Spring::new(ms(450), 0.85)?)?;
    assert_f64_eq(a.velocity().0[0].get(), 37.0);
    assert!(a.playback_rate(f64::NAN).is_err());
    Ok(())
}

#[test]
fn expired_host_can_rebind_without_losing_progress_or_pause() -> TestResult {
    let a = Animation::new(0.0_f64)?;
    {
        let host = Motion::default();
        host.bind(&a)?;
        a.play(frames()?, Playback::default());
        host.advance(ms(400));
        a.pause();
    }
    let position = a.get();
    let host = Motion::default();
    host.bind(&a)?;
    host.bind(&a)?;
    host.advance(ms(10));
    assert_f64_eq(a.get(), position);
    a.resume();
    host.advance(ms(110));
    assert_f64_eq(a.get(), 50.0);
    Ok(())
}

#[test]
fn an_animation_bound_before_the_first_frame_starts_when_the_time_source_reads() -> TestResult {
    let uptime = ms(36_000_000);
    let host = Motion::default();
    host.time_source(move || uptime);
    let a = Animation::new(0.0_f64)?;
    a.animate_to(100.0, Tween::new(ms(1000)))?;
    host.bind(&a)?;
    host.advance(uptime + ms(500));
    assert!(a.is_running());
    assert!(a.get() > 0.0 && a.get() < 100.0);
    Ok(())
}

#[test]
fn independently_paced_hosts_cannot_compete_for_one_track() -> TestResult {
    let a = Animation::new(0.0_f64)?;
    let first = Motion::default();
    let second = Motion::default();
    first.bind(&a)?;
    assert_eq!(second.bind(&a), Err(BindError::OtherMotion));
    Ok(())
}

#[test]
fn tuples_and_arrays_keep_properties_on_one_atomic_timeline() -> TestResult {
    let motion = Motion::default();
    let a = motion.animation(([Point::new(0.dp(), 0.dp()); 2], 0.0_f64))?;
    a.animate_to(
        ([Point::new(100.dp(), 40.dp()); 2], 1.0),
        Tween::new(ms(1000)),
    )?;
    motion.advance(ms(500));
    assert_eq!(a.get(), ([Point::new(50.dp(), 20.dp()); 2], 0.5));
    Ok(())
}

#[test]
fn exact_easing_is_available_and_continuous_tweens_arrive_without_acceleration() -> TestResult {
    let duration = ms(1000);
    let started = duration / 4;
    let arrival = started + duration;
    let host = Motion::default();
    let exact = host.animation(0.0_f64)?;
    exact.animate_to(
        100.0,
        Tween::new(duration)
            .easing(Easing::Linear)
            .preserve_velocity(false),
    )?;
    host.advance(started);
    assert_f64_eq(exact.get(), 25.0);
    assert_f64_eq(exact.velocity().0[0].get(), 100.0);
    let smooth = host.animation(0.0_f64)?;
    smooth.animate_to_with_velocity(100.0, Vector::try_new([30.0])?, Tween::new(duration))?;
    let acceleration = |before: Duration| {
        host.advance(
            arrival
                .checked_sub(before)
                .required("a time before the arrival")?,
        );
        Ok(smooth.velocity().0[0].get().abs() / before.as_secs_f64())
    };
    require_closing_with_step(1.0, acceleration)?;
    host.advance(arrival);
    assert_f64_eq(smooth.get(), 100.0);
    assert!(!smooth.is_running());
    Ok(())
}

#[test]
fn native_mutations_rebase_after_idle_without_requiring_timer_ticks() -> TestResult {
    let wall = std::rc::Rc::new(std::cell::Cell::new(Duration::ZERO));
    let clock = wall.clone();
    let host = Motion::default();
    host.time_source(move || clock.get());
    let a = host.animation(0.0_f64)?;
    wall.set(ms(10_000));
    a.animate_to(100.0, Tween::new(ms(1000)))?;
    host.advance(ms(10_100));
    let moving = a.get();
    assert!(moving > 0.0 && moving < 5.0);
    wall.set(ms(10_100));
    a.pause();
    wall.set(ms(30_000));
    a.resume();
    host.advance(ms(30_000));
    assert_f64_eq(a.get(), moving);
    host.advance(ms(30_100));
    assert!(a.get() > moving && a.get() < 10.0);
    Ok(())
}

#[test]
fn a_scale_animated_past_its_range_is_the_nearest_end() -> TestResult {
    use crate::units::ScaleFactor;
    let range = ScaleFactor::RANGE;
    let (smallest, largest) = (
        ScaleFactor::try_new(*range.start())?,
        ScaleFactor::try_new(*range.end())?,
    );
    for scale in [smallest, largest] {
        for (overshoot, end) in [(-1000, smallest), (1000, largest)] {
            assert_eq!(scale.at(scale.vector()? + overshoot), end);
        }
    }
    Ok(())
}

#[test]
fn a_checked_value_animated_past_its_range_is_the_nearest_end() -> TestResult {
    use crate::scene::FontWeight;
    use crate::units::{Fraction, NonNegative, NonNegativeDp};
    assert_eq!(
        NonNegativeDp::ZERO.at(Finite::from(-5)),
        NonNegativeDp::ZERO
    );
    assert_eq!(NonNegative::ZERO.at(Finite::from(-5)), NonNegative::ZERO);
    assert_eq!(Fraction::ONE.at(Finite::from(1000)), Fraction::ONE);
    assert_eq!(Fraction::ONE.at(Finite::from(-1000)), Fraction::ZERO);
    let weight = FontWeight::NORMAL;
    assert_eq!(weight.at(Finite::from(2000)), FontWeight::try_new(1000.0)?);
    assert_eq!(weight.at(Finite::from(-3)), FontWeight::try_new(1.0)?);
    Ok(())
}

#[test]
fn a_part_that_appears_in_a_retargeted_motion_shows_its_faded_start_at_once() -> TestResult {
    use crate::effects::Glass;
    use crate::units::{NonNegative, NonNegativeDp};
    let glass = Glass {
        refraction: NonNegativeDp::try_new(12.dp())?,
        dispersion: NonNegativeDp::try_new(0.7.dp())?,
        rim: NonNegative::try_new(0.14)?,
    };
    let motion = Motion::default();
    let a = motion.animation(None)?;
    motion.advance(ms(0));
    a.animate_to(Some(glass), Tween::new(ms(1000)))?;
    assert_eq!(a.get(), Some(glass.faded()));
    Ok(())
}

#[test]
fn a_value_or_a_velocity_that_is_not_finite_is_refused() -> TestResult {
    let not_finite = Err(AnimationError::Value(NumberError::NotFinite));
    assert_eq!(Animation::new(f64::NAN).err(), not_finite.err());
    assert_eq!(
        Motion::default().animation(f64::INFINITY).err(),
        not_finite.err()
    );
    let a = Animation::new(0.0_f64)?;
    let spec = MotionSpec::from(Tween::new(ms(100)));
    assert_eq!(a.animate_to(f64::INFINITY, spec), not_finite);
    assert_eq!(Vector::try_new([f64::NAN]), Err(NumberError::NotFinite));
    assert_eq!(a.snap(f64::NAN), not_finite);
    assert_f64_eq(a.target(), 0.0);
    assert!(a.is_finished());
    Ok(())
}
