// SPDX-License-Identifier: GPL-3.0-only

#[cfg(test)]
mod color_tests;
mod easing;
mod keyframes;
mod morph;
mod motion_scale;
mod motion_spec;
#[cfg(test)]
mod overshoot_tests;
mod parts;
#[cfg(test)]
mod playing_tests;
mod program;
mod reach;
#[cfg(test)]
mod reach_tests;
#[cfg(test)]
mod reduced_motion_tests;
#[cfg(test)]
mod shape_tests;
#[cfg(test)]
mod shift_tests;
mod spring;
#[cfg(test)]
mod spring_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timer_tests;
mod track;
mod value;

pub use easing::{CubicBezier, Easing, EasingError};
pub use keyframes::{Direction, Keyframe, Keyframes, KeyframesError, Playback, Repeat};
pub use morph::{Closure, Contour, ContourError};
pub use motion_spec::{MotionSpec, Tween};
pub(crate) use parts::{Fading, entry};
pub use program::{MotionError, Playing, Program, Timing};
pub use spring::{Spring, SpringError};
pub(crate) use track::finite;
pub use track::{
    Animation, AnimationError, BindError, Bindable, Motion, PlaybackRate, PlaybackRateError, Timer,
};
pub use value::{Animatable, Composite, Trajectory, Vector, VectorSpace};
pub(crate) use value::{FiniteValue, composite_fields, nested};
