// SPDX-License-Identifier: GPL-3.0-only
use super::{PieceSource, RunKey};
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{ImageTexture, Shading};
use lavashell_draw_shaders::{
    BlendRoute, Brushing, MenuGroup, Partition, ShaderFeature, ShaderFeatures, ShaderGroup,
};
use lavashell_enum_values::FlagSet;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AxisShapeRunState {
    group: ShaderGroup,
    needs: ShaderFeatures,
}

#[derive(Debug, Default)]
pub(super) struct CoalescibleRuns {
    by_route: HashMap<BlendRoute, Vec<usize>>,
}

pub(super) fn is_axis_coalescible_needs(needs: ShaderFeatures) -> bool {
    needs.is_subset_of(ShaderFeatures::new([ShaderFeature::AxisRounded]))
}

fn is_axis_coalescible(group: ShaderGroup) -> bool {
    is_axis_coalescible_needs(group.features())
}

pub(super) const fn is_solid_shape<Sampling>(source: &PieceSource<Sampling>) -> bool {
    matches!(
        source,
        PieceSource::Brushed {
            mask: None,
            image: None
        }
    )
}

impl AxisShapeRunState {
    pub(super) fn from_piece<Sampling>(
        source: &PieceSource<Sampling>,
        group: ShaderGroup,
        needs: ShaderFeatures,
    ) -> Option<Self> {
        (is_solid_shape(source) && is_axis_coalescible(group) && is_axis_coalescible_needs(needs))
            .then_some(Self { group, needs })
    }

    pub(super) fn merge(self, incoming: Self, partition: &Partition) -> Option<Self> {
        let combined_needs = self.needs.union(incoming.needs);
        let group = if self.group == incoming.group {
            self.group
        } else {
            let promoted = partition.group_of(combined_needs);
            if !is_axis_coalescible(promoted) {
                return None;
            }
            promoted
        };
        Some(Self {
            group,
            needs: combined_needs,
        })
    }

    pub(super) const fn shading<Sampling>(self) -> Shading<Sampling> {
        Shading::Built(Brushing::Shape, self.group)
    }

    pub(super) fn promoted_to_axis(self) -> bool {
        self.group == MenuGroup::AxisRounded.group()
            && self.needs.contains(ShaderFeature::AxisRounded)
    }
}

impl CoalescibleRuns {
    pub(super) fn candidates(&self, route: BlendRoute) -> Option<&[usize]> {
        self.by_route.get(&route).map(Vec::as_slice)
    }

    pub(super) fn record(&mut self, route: BlendRoute, index: usize) {
        self.by_route.entry(route).or_default().push(index);
    }

    pub(super) fn clear(&mut self) {
        self.by_route.clear();
    }
}

#[derive(Debug)]
pub(super) enum RunState<Sampling> {
    AxisShape {
        route: BlendRoute,
        shape: AxisShapeRunState,
    },
    Exact(RunKey<Sampling>),
}

impl<Sampling: ExternalSamplingKey> RunState<Sampling> {
    pub(super) const fn route(&self) -> BlendRoute {
        match self {
            Self::AxisShape { route, .. } => *route,
            Self::Exact(key) => key.route,
        }
    }

    pub(super) fn shading(&self) -> Shading<Sampling> {
        match self {
            Self::AxisShape { shape, .. } => shape.shading(),
            Self::Exact(key) => key.shading,
        }
    }

    pub(super) fn promoted_to_axis(&self) -> bool {
        match self {
            Self::AxisShape { shape, .. } => shape.promoted_to_axis(),
            Self::Exact(_) => false,
        }
    }

    pub(super) fn into_textures(self) -> (Option<AtlasPage>, Option<ImageTexture<Sampling>>) {
        match self {
            Self::AxisShape { .. } => (None, None),
            Self::Exact(key) => key.source.textures(),
        }
    }

    pub(super) fn matches_exact(&self, key: &RunKey<Sampling>) -> bool {
        matches!(self, Self::Exact(existing) if existing == key)
    }

    pub(super) const fn axis_shape(&self) -> Option<AxisShapeRunState> {
        match self {
            Self::AxisShape { shape, .. } => Some(*shape),
            Self::Exact(_) => None,
        }
    }
}
