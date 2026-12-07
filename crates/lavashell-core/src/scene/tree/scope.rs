// SPDX-License-Identifier: GPL-3.0-only
use crate::effects::{SourceFilter, effect_layer_spread};
use crate::geometry::Rect;
use crate::shape::{Corners, Radius};
use crate::units::{Dp, NonNegativeDp};
use std::ops::Deref;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GroupScope {
    Clip {
        rect: Rect,
        corners: Corners<Radius>,
    },
    Effect {
        bounds: Rect,
        blur: NonNegativeDp,
        filter: Option<SourceFilter>,
    },
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
pub struct SharedScope(
    #[cfg_attr(feature = "serde", serde(with = "crate::encoding::shared_value"))] Arc<GroupScope>,
);

impl From<GroupScope> for SharedScope {
    fn from(scope: GroupScope) -> Self {
        Self(Arc::new(scope))
    }
}

impl Deref for SharedScope {
    type Target = GroupScope;

    fn deref(&self) -> &GroupScope {
        &self.0
    }
}

impl GroupScope {
    pub(crate) fn spread(&self) -> Dp {
        match self {
            Self::Clip { .. } => Dp::ZERO,
            Self::Effect { blur, filter, .. } => effect_layer_spread(*blur, filter.as_ref()),
        }
    }

    pub(crate) fn filtered_bounds(&self) -> Option<Rect> {
        match self {
            Self::Effect {
                bounds,
                filter: Some(_),
                ..
            } => Some(*bounds),
            Self::Effect { filter: None, .. } | Self::Clip { .. } => None,
        }
    }

    pub(crate) fn visible_area(&self) -> Rect {
        match self {
            Self::Clip { rect, .. } => *rect,
            Self::Effect { bounds, filter, .. } => bounds.outset(
                filter
                    .as_ref()
                    .map_or(Dp::ZERO, |filter| filter.outset.get()),
            ),
        }
    }
}
