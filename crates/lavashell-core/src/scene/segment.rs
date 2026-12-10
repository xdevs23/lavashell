// SPDX-License-Identifier: GPL-3.0-only
use crate::geometry::Point;
use std::ops::Deref;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Segment {
    Line(Point),
    Quadratic {
        control: Point,
        to: Point,
    },
    Cubic {
        first_control: Point,
        second_control: Point,
        to: Point,
    },
}

impl Segment {
    pub fn points(self) -> impl Iterator<Item = Point> {
        let (points, count) = match self {
            Self::Line(to) => ([to; 3], 1),
            Self::Quadratic { control, to } => ([control, to, to], 2),
            Self::Cubic {
                first_control,
                second_control,
                to,
            } => ([first_control, second_control, to], 3),
        };
        points.into_iter().take(count)
    }
}

#[derive(Clone, Debug)]
pub enum PathSegments {
    Static(&'static [Segment]),
    Shared(Arc<[Segment]>),
}

impl PathSegments {
    #[must_use]
    pub fn as_slice(&self) -> &[Segment] {
        match self {
            Self::Static(segments) => segments,
            Self::Shared(segments) => segments,
        }
    }
}

impl Deref for PathSegments {
    type Target = [Segment];

    fn deref(&self) -> &[Segment] {
        self.as_slice()
    }
}

impl PartialEq for PathSegments {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl From<Vec<Segment>> for PathSegments {
    fn from(segments: Vec<Segment>) -> Self {
        Self::Shared(Arc::from(segments))
    }
}

impl FromIterator<Segment> for PathSegments {
    fn from_iter<T: IntoIterator<Item = Segment>>(iter: T) -> Self {
        Self::Shared(iter.into_iter().collect())
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for PathSegments {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(self.as_slice(), serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for PathSegments {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        crate::encoding::shared_slice::deserialize(deserializer).map(Self::Shared)
    }
}

pub(crate) fn path_points(start: Point, segments: &[Segment]) -> impl Iterator<Item = Point> + '_ {
    std::iter::once(start).chain(segments.iter().flat_map(|segment| segment.points()))
}
