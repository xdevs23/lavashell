// SPDX-License-Identifier: GPL-3.0-only
use super::{Playing, Program, end_velocities};
use crate::animation::reach::Reach;
use crate::animation::{MotionSpec, Tween, Vector, VectorSpace};
use crate::units::{Dp, Finite, Positive};

const START_VELOCITY_WEIGHT: Reach =
    Reach::between(Finite::ZERO, crate::constant!(Finite::try_new(16.0 / 81.0)));

const END_VELOCITY_WEIGHT: Reach = Reach::between(
    crate::constant!(Finite::try_new(-16.0 / 81.0)),
    Finite::ZERO,
);

impl Playing<Dp> {
    pub(crate) fn reach(&self) -> Reach {
        self.program().reach()
    }
}

impl Program<Dp> {
    fn reach(&self) -> Reach {
        match self {
            Self::Target {
                from,
                to: to @ Vector([target]),
                velocity,
                spec,
                ..
            } => match spec {
                MotionSpec::Instant => Reach::at(*target),
                MotionSpec::Tween(tween) => tweened_reach(*from, *to, *velocity, *tween),
                MotionSpec::Spring(spring) => spring.reach(*from, *to, *velocity),
            },
            Self::Frames { frames, .. } => frames.reach(),
        }
    }
}

fn tweened_reach(from: Vector<1>, to: Vector<1>, velocity: Vector<1>, tween: Tween) -> Reach {
    let (Vector([start]), delta @ Vector([change])) = (from, to.sub(&from));
    let eased = Reach::at(start).plus(tween.easing.reach().times(change));
    let Ok(seconds) = Positive::try_from(tween.duration) else {
        return eased;
    };
    let (Vector([leaving]), Vector([arriving])) = end_velocities(&delta, &velocity, tween, seconds);
    eased
        .plus(START_VELOCITY_WEIGHT.times(leaving))
        .plus(END_VELOCITY_WEIGHT.times(arriving))
}
