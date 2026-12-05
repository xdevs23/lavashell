// SPDX-License-Identifier: GPL-3.0-only
use crate::units::{Dp, DpPerSecond};
use crate::view::InputTime;
use std::collections::VecDeque;
use std::time::Duration;

const HORIZON: Duration = Duration::from_millis(100);
const HISTORY: usize = 20;
const ASSUME_POINTER_STOPPED: Duration = Duration::from_millis(40);

#[derive(Default)]
pub(super) struct VelocityTracker {
    samples: VecDeque<(InputTime, Dp)>,
}

impl VelocityTracker {
    pub fn add(&mut self, time: InputTime, at: Dp) {
        match self.samples.front_mut() {
            Some(newest) if newest.0 == time => newest.1 = at,
            newest => {
                let continues = newest.is_some_and(|&mut (newest, _)| {
                    (time.0.checked_sub(newest.0))
                        .is_some_and(|since| since <= ASSUME_POINTER_STOPPED)
                });
                if !continues {
                    self.samples.clear();
                }
                self.samples.push_front((time, at));
                self.samples.truncate(HISTORY);
            }
        }
    }

    pub fn velocity_at_lift(&self, lift: InputTime) -> DpPerSecond {
        let Some(&(newest, at)) = self.samples.front() else {
            return DpPerSecond::ZERO;
        };
        if (lift.0.checked_sub(newest.0)).is_none_or(|held| held > ASSUME_POINTER_STOPPED) {
            return DpPerSecond::ZERO;
        }
        let recent = (self.samples.iter())
            .filter(|(time, _)| newest.0.saturating_sub(time.0) <= HORIZON)
            .map(|(time, position)| {
                let before = newest.0.saturating_sub(time.0).as_secs_f64();
                (-before, (*position - at).get())
            });
        let velocity = DpPerSecond::new(fitted_slope_at_zero(recent));
        if velocity.is_finite() {
            velocity
        } else {
            DpPerSecond::ZERO
        }
    }
}

fn fitted_slope_at_zero(samples: impl Iterator<Item = (f64, f64)>) -> f64 {
    let mut sums = [0.0; 5];
    let mut weighted = [0.0; 3];
    for (time, position) in samples {
        let powers = [
            1.0,
            time,
            time * time,
            time * time * time,
            time * time * time * time,
        ];
        for (sum, power) in sums.iter_mut().zip(powers) {
            *sum += power;
        }
        for (sum, power) in weighted.iter_mut().zip(powers) {
            *sum += power * position;
        }
    }
    let [count, t1, t2, t3, t4] = sums;
    let [x0, x1, x2] = weighted;
    let quadratic = determinant([[count, t1, t2], [t1, t2, t3], [t2, t3, t4]]);
    if count >= 3.0 && quadratic != 0.0 {
        return determinant([[count, x0, t2], [t1, x1, t3], [t2, x2, t4]]) / quadratic;
    }
    let linear = count * t2 - t1 * t1;
    if linear == 0.0 {
        0.0
    } else {
        (count * x1 - t1 * x0) / linear
    }
}

fn determinant([[m00, m01, m02], [m10, m11, m12], [m20, m21, m22]]: [[f64; 3]; 3]) -> f64 {
    m00 * (m11 * m22 - m12 * m21) - m01 * (m10 * m22 - m12 * m20) + m02 * (m10 * m21 - m11 * m20)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::float_asserts::{assert_f64_eq, assert_f64_within};
    use crate::units::DpExt;

    const LEAST_SQUARES_ROUNDING: f64 = 1e-6;

    fn tracked(samples: &[(u64, f64)]) -> VelocityTracker {
        let mut tracker = VelocityTracker::default();
        for &(millis, at) in samples {
            tracker.add(InputTime(Duration::from_millis(millis)), at.dp());
        }
        tracker
    }

    fn at_millis(millis: u64) -> InputTime {
        InputTime(Duration::from_millis(millis))
    }

    #[test]
    fn a_steady_drag_moves_at_its_distance_over_time() {
        let tracker = tracked(&[(0, 0.0), (10, -10.0), (20, -20.0), (30, -30.0)]);
        assert_f64_within(
            tracker.velocity_at_lift(at_millis(30)).get(),
            -1000.0,
            LEAST_SQUARES_ROUNDING,
        );
    }

    #[test]
    fn a_decelerating_drag_moves_at_the_speed_of_its_last_moment() {
        let samples: Vec<_> = (0..=8_u32)
            .map(|step| {
                let seconds = f64::from(step) * 0.01;
                (
                    u64::from(step) * 10,
                    2000.0 * seconds - 10_000.0 * seconds * seconds,
                )
            })
            .collect();
        let tracker = tracked(&samples);
        assert_f64_within(
            tracker.velocity_at_lift(at_millis(80)).get(),
            400.0,
            LEAST_SQUARES_ROUNDING,
        );
    }

    #[test]
    fn only_samples_within_the_horizon_count() {
        let tracker = tracked(&[(0, 500.0), (40, 0.0), (80, 40.0), (120, 80.0), (160, 120.0)]);
        assert_f64_within(
            tracker.velocity_at_lift(at_millis(160)).get(),
            1000.0,
            LEAST_SQUARES_ROUNDING,
        );
    }

    #[test]
    fn holding_still_before_lifting_does_not_move() {
        let tracker = tracked(&[(0, 0.0), (10, 30.0), (20, 60.0)]);
        assert_f64_eq(tracker.velocity_at_lift(at_millis(61)).get(), 0.0);
        assert_f64_within(
            tracker.velocity_at_lift(at_millis(60)).get(),
            3000.0,
            LEAST_SQUARES_ROUNDING,
        );
    }

    #[test]
    fn moving_again_after_holding_still_forgets_the_earlier_drag() {
        let tracker = tracked(&[(0, 0.0), (10, 300.0), (100, 300.0), (110, 290.0)]);
        assert_f64_within(
            tracker.velocity_at_lift(at_millis(110)).get(),
            -1000.0,
            LEAST_SQUARES_ROUNDING,
        );
    }

    #[test]
    fn samples_without_time_between_them_give_no_movement() {
        let tracker = tracked(&[(0, 0.0), (0, 50.0)]);
        assert_f64_eq(tracker.velocity_at_lift(at_millis(0)).get(), 0.0);
        assert_f64_eq(
            VelocityTracker::default()
                .velocity_at_lift(at_millis(0))
                .get(),
            0.0,
        );
    }

    #[test]
    fn a_sample_from_before_the_newest_starts_the_drag_over_from_it() {
        let wrapped = u64::from(u32::MAX);
        let mut tracker = tracked(&[(wrapped - 20, 0.0), (wrapped - 10, 300.0), (wrapped, 600.0)]);
        for (millis, at) in [(10, 0.0), (20, -10.0), (30, -20.0)] {
            tracker.add(at_millis(millis), at.dp());
        }
        assert_f64_within(
            tracker.velocity_at_lift(at_millis(30)).get(),
            -1000.0,
            LEAST_SQUARES_ROUNDING,
        );
    }

    #[test]
    fn a_lift_from_before_the_newest_sample_does_not_move() {
        let tracker = tracked(&[(500, 0.0), (510, 300.0), (520, 600.0)]);
        assert_f64_eq(tracker.velocity_at_lift(at_millis(519)).get(), 0.0);
        assert_f64_eq(tracker.velocity_at_lift(at_millis(10)).get(), 0.0);
    }
}
