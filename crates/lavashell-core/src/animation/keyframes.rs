// SPDX-License-Identifier: GPL-3.0-only
use super::motion_scale::MotionScale;
use super::reach::Reach;
use super::{Animatable, Easing, FiniteValue, Trajectory, Vector, VectorSpace};
use crate::units::{Dp, Finite, NumberError, Positive};
use std::time::Duration;

#[derive(Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(
        serialize = "T: serde::Serialize, T::Vector: serde::Serialize",
        deserialize = "T: serde::Deserialize<'de>, T::Vector: serde::Deserialize<'de>"
    ))
)]
pub struct Keyframe<T: Animatable> {
    pub at: Duration,
    pub value: T,
    pub easing: Easing,
    pub tangent: Option<T::Vector>,
}

impl<T: Animatable> Keyframe<T> {
    pub fn new(at: Duration, value: T) -> Self {
        Self {
            at,
            value,
            easing: Easing::Smooth,
            tangent: None,
        }
    }

    #[must_use]
    pub fn easing(mut self, easing: Easing) -> Self {
        self.easing = easing;
        self
    }

    #[must_use]
    pub fn tangent(mut self, tangent: T::Vector) -> Self {
        self.tangent = Some(tangent);
        self
    }
}

const START_TANGENT_WEIGHT: Reach =
    Reach::between(Finite::ZERO, crate::constant!(Finite::try_new(4.0 / 27.0)));

const END_TANGENT_WEIGHT: Reach =
    Reach::between(crate::constant!(Finite::try_new(-4.0 / 27.0)), Finite::ZERO);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyframesError {
    #[error("keyframes need at least two strictly increasing times, beginning at zero")]
    Times,
    #[error("keyframe values and the motion between them must be finite")]
    NotFinite(#[source] NumberError),
}

#[derive(Clone, PartialEq)]
pub struct Keyframes<T: Animatable> {
    first: Frame<T>,
    middle: Vec<Frame<T>>,
    last: Frame<T>,
    segments: Vec<Segment<T>>,
}

#[derive(Clone, PartialEq)]
struct Frame<T: Animatable> {
    keyframe: Keyframe<T>,
    vector: T::Vector,
}

#[derive(Clone, PartialEq)]
struct Segment<T: Animatable> {
    starts: Duration,
    ends: Duration,
    seconds: Positive,
    frame: T,
    from: T::Vector,
    tangent: T::Vector,
    end: T::Vector,
    end_tangent: T::Vector,
    hermite: bool,
    easing: Easing,
}

impl<T: Animatable> Keyframes<T> {
    pub fn new(frames: impl IntoIterator<Item = Keyframe<T>>) -> Result<Self, KeyframesError> {
        let mut frames = frames.into_iter().map(Frame::new);
        let first = frames.next().ok_or(KeyframesError::Times)??;
        let mut middle: Vec<_> = frames.collect::<Result<_, _>>()?;
        let last = middle.pop().ok_or(KeyframesError::Times)?;
        let mut keyframes = Self {
            first,
            middle,
            last,
            segments: Vec::new(),
        };
        if !keyframes.first.keyframe.at.is_zero() {
            return Err(KeyframesError::Times);
        }
        keyframes.segments = (keyframes.pairs())
            .map(|(before, after)| Segment::between(before, &after.keyframe))
            .collect::<Result<_, _>>()?;
        Ok(keyframes)
    }

    fn frames(&self) -> impl Iterator<Item = &Frame<T>> {
        std::iter::once(&self.first)
            .chain(&self.middle)
            .chain(std::iter::once(&self.last))
    }

    fn pairs(&self) -> impl Iterator<Item = (&Frame<T>, &Frame<T>)> {
        self.frames().zip(self.frames().skip(1))
    }

    pub fn duration(&self) -> Duration {
        self.last.keyframe.at
    }

    pub fn first(&self) -> &T {
        &self.first.keyframe.value
    }

    pub fn last(&self) -> &T {
        &self.last.keyframe.value
    }

    pub(crate) fn finite_first(&self) -> FiniteValue<T> {
        self.first.finite()
    }

    pub(crate) fn finite_last(&self) -> FiniteValue<T> {
        self.last.finite()
    }

    pub(crate) fn mapped<U: Animatable>(
        &self,
        end: &U,
        position: impl Fn(&T::Vector) -> U::Vector,
        direction: impl Fn(&T::Vector, &T::Vector) -> U::Vector,
    ) -> Keyframes<U> {
        let frame = |frame: &Frame<T>| frame.mapped(end, &position, &direction);
        Keyframes {
            first: frame(&self.first),
            middle: self.middle.iter().map(frame).collect(),
            last: frame(&self.last),
            segments: (self.segments.iter())
                .map(|segment| segment.mapped(end, &position, &direction))
                .collect(),
        }
    }

    pub fn sample(&self, elapsed: Duration) -> (T, Trajectory<T::Vector>) {
        if let Some(segment) = self.segments.iter().find(|segment| elapsed < segment.ends) {
            segment.sample(elapsed)
        } else {
            let rest = self.finite_last();
            (rest.value, Trajectory::at_rest(rest.vector))
        }
    }
}

impl Keyframes<Dp> {
    pub(crate) fn reach(&self) -> Reach {
        let Vector([first]) = self.first.vector;
        (self.segments.iter()).fold(Reach::at(first), |reach, segment| {
            reach.hull(segment.reach())
        })
    }
}

impl<T: Animatable> Frame<T> {
    fn new(keyframe: Keyframe<T>) -> Result<Self, KeyframesError> {
        let vector = keyframe.value.vector().map_err(KeyframesError::NotFinite)?;
        Ok(Self { keyframe, vector })
    }

    fn finite(&self) -> FiniteValue<T> {
        FiniteValue {
            value: self.keyframe.value.clone(),
            vector: self.vector.clone(),
        }
    }

    fn mapped<U: Animatable>(
        &self,
        end: &U,
        position: impl Fn(&T::Vector) -> U::Vector,
        direction: impl Fn(&T::Vector, &T::Vector) -> U::Vector,
    ) -> Frame<U> {
        let vector = position(&self.vector);
        Frame {
            keyframe: Keyframe {
                at: self.keyframe.at,
                value: end.at(vector.clone()),
                easing: self.keyframe.easing,
                tangent: (self.keyframe.tangent.as_ref())
                    .map(|tangent| direction(&self.vector, tangent)),
            },
            vector,
        }
    }
}

impl<T: Animatable> Segment<T> {
    fn between(before: &Frame<T>, after: &Keyframe<T>) -> Result<Self, KeyframesError> {
        let Frame {
            keyframe: before,
            vector,
        } = before;
        let seconds = (after.at.checked_sub(before.at))
            .and_then(|length| Positive::try_from(length).ok())
            .ok_or(KeyframesError::Times)?;
        let start = Trajectory {
            velocity: before.tangent.clone().unwrap_or_else(T::Vector::zero),
            ..Trajectory::at_rest(vector.clone())
        };
        let frame = after.value.spanning(&before.value);
        let Trajectory {
            position: from,
            velocity: tangent,
            end,
        } = (frame.retarget(&before.value, start)).map_err(KeyframesError::NotFinite)?;
        Ok(Self {
            starts: before.at,
            ends: after.at,
            seconds,
            frame,
            from,
            tangent,
            end,
            end_tangent: after.tangent.clone().unwrap_or_else(T::Vector::zero),
            hermite: before.tangent.is_some() || after.tangent.is_some(),
            easing: before.easing,
        })
    }

    fn mapped<U: Animatable>(
        &self,
        end: &U,
        position: impl Fn(&T::Vector) -> U::Vector,
        direction: impl Fn(&T::Vector, &T::Vector) -> U::Vector,
    ) -> Segment<U> {
        Segment {
            starts: self.starts,
            ends: self.ends,
            seconds: self.seconds,
            frame: end.at(position(&self.end)),
            from: position(&self.from),
            tangent: direction(&self.from, &self.tangent),
            end: position(&self.end),
            end_tangent: direction(&self.end, &self.end_tangent),
            hermite: self.hermite,
            easing: self.easing,
        }
    }

    fn sample(&self, elapsed: Duration) -> (T, Trajectory<T::Vector>) {
        let seconds = self.seconds;
        let along = Finite::from(elapsed.saturating_sub(self.starts)) / seconds;
        let vectors = [&self.from, &self.end, &self.tangent, &self.end_tangent];
        let (position, velocity) =
            MotionScale::sampled(vectors, |[from, end, tangent, end_tangent]| {
                let delta = end.sub(from);
                if self.hermite {
                    let v0 = tangent.scale(Finite::from(seconds));
                    let v1 = end_tangent.scale(Finite::from(seconds));
                    let (smooth, smooth_slope) = Easing::Smooth.sample(along);
                    let p = from
                        .add(&delta.scale(smooth))
                        .add(&v0.scale(along * (1 - along).powi(2)))
                        .add(&v1.scale(along * along * (along - 1)));
                    let v = delta
                        .scale(smooth_slope)
                        .add(&v0.scale(1 - 4 * along + 3 * along * along))
                        .add(&v1.scale(3 * along * along - 2 * along))
                        .scale(Finite::ONE / seconds);
                    (p, v)
                } else {
                    let (progress, slope) = self.easing.sample(along);
                    (
                        from.add(&delta.scale(progress)),
                        delta.scale(slope / seconds),
                    )
                }
            });
        let trajectory = Trajectory {
            position,
            velocity,
            end: self.end.clone(),
        };
        (self.frame.clone(), trajectory)
    }
}

impl Segment<Dp> {
    fn reach(&self) -> Reach {
        let (Vector([from]), Vector([end])) = (self.from, self.end);
        let moved = |easing: Easing| Reach::at(from).plus(easing.reach().times(end - from));
        if !self.hermite {
            return moved(self.easing);
        }
        let seconds = Finite::from(self.seconds);
        let (Vector([leaving]), Vector([arriving])) = (self.tangent, self.end_tangent);
        moved(Easing::Smooth)
            .plus(START_TANGENT_WEIGHT.times(leaving * seconds))
            .plus(END_TANGENT_WEIGHT.times(arriving * seconds))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Repeat {
    #[default]
    Once,
    Count(u32),
    Forever,
}

impl Repeat {
    #[must_use]
    pub fn cycles(self) -> Option<u32> {
        match self {
            Self::Once => Some(1),
            Self::Count(count) => Some(count.max(1)),
            Self::Forever => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Direction {
    #[default]
    Forward,
    Alternate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Playback {
    pub repeat: Repeat,
    pub direction: Direction,
}

#[cfg(feature = "serde")]
impl<T: Animatable + serde::Serialize> serde::Serialize for Keyframes<T>
where
    T::Vector: serde::Serialize,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.frames().map(|frame| &frame.keyframe))
    }
}

#[cfg(feature = "serde")]
impl<'de, T: Animatable + serde::Deserialize<'de>> serde::Deserialize<'de> for Keyframes<T>
where
    T::Vector: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let frames: Vec<Keyframe<T>> = crate::encoding::sequence(deserializer)?;
        Self::new(frames).map_err(serde::de::Error::custom)
    }
}
