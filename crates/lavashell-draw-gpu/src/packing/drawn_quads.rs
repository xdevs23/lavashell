// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{PixelRect, Placement};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum DrawnQuads {
    #[default]
    Empty,
    One(PixelRect),
    Many {
        bounds: PixelRect,
        quads: Box<[PixelRect]>,
    },
}

impl DrawnQuads {
    pub(super) fn from_slice(quads: &[PixelRect]) -> Self {
        match quads {
            [] => Self::Empty,
            [only] => Self::One(*only),
            [first, rest @ ..] => {
                let bounds = rest.iter().copied().fold(*first, PixelRect::union);
                Self::Many {
                    bounds,
                    quads: Box::from(quads),
                }
            }
        }
    }

    pub(super) const fn bounds(&self) -> Option<PixelRect> {
        match self {
            Self::Empty => None,
            Self::One(rect) | Self::Many { bounds: rect, .. } => Some(*rect),
        }
    }

    pub(super) fn as_slice(&self) -> &[PixelRect] {
        match self {
            Self::Empty => &[],
            Self::One(rect) => std::slice::from_ref(rect),
            Self::Many { quads, .. } => quads,
        }
    }

    pub(super) fn placed_by(&self, placement: Placement) -> Self {
        match self {
            Self::Empty => Self::Empty,
            Self::One(rect) => placement.visible(*rect).map_or(Self::Empty, Self::One),
            Self::Many { quads, .. } => quads
                .iter()
                .filter_map(|&quad| placement.visible(quad))
                .collect(),
        }
    }
}

impl FromIterator<PixelRect> for DrawnQuads {
    fn from_iter<I: IntoIterator<Item = PixelRect>>(quads: I) -> Self {
        let mut iter = quads.into_iter();
        let Some(first) = iter.next() else {
            return Self::Empty;
        };
        let Some(second) = iter.next() else {
            return Self::One(first);
        };
        let mut bounds = first.union(second);
        let mut collected = Vec::with_capacity(2 + iter.size_hint().0);
        collected.push(first);
        collected.push(second);
        for quad in iter {
            bounds = bounds.union(quad);
            collected.push(quad);
        }
        Self::Many {
            bounds,
            quads: collected.into_boxed_slice(),
        }
    }
}
