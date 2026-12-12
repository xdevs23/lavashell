// SPDX-License-Identifier: GPL-3.0-only
use super::{PieceSource, RunKey};
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{ImageTexture, Shading};
use lavashell_draw_shaders::{
    BlendRoute, Brushing, Partition, ShaderFeature, ShaderFeatures, ShaderGroup,
};
use lavashell_enum_values::FlagSet;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BrushedBucket {
    AxisCoalescible,
    Exact(ShaderGroup),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BrushedRunState {
    mask: Option<AtlasPage>,
    ramp: Option<AtlasPage>,
    group: ShaderGroup,
    needs: ShaderFeatures,
}

#[derive(Debug, Default)]
pub(super) struct CoalescibleRuns {
    by_bucket: HashMap<(BlendRoute, BrushedBucket), Vec<usize>>,
}

pub(super) const fn brushed_kind(has_mask: bool, has_ramp: bool) -> Brushing {
    match (has_mask, has_ramp) {
        (false, false) => Brushing::Shape,
        (true, false) => Brushing::Glyph,
        (false, true) => Brushing::Ramp,
        (true, true) => Brushing::GlyphRamp,
    }
}

pub(super) fn is_axis_coalescible_needs(needs: ShaderFeatures) -> bool {
    needs.is_subset_of(ShaderFeatures::new([ShaderFeature::AxisRounded]))
}

fn is_axis_coalescible(group: ShaderGroup) -> bool {
    is_axis_coalescible_needs(group.features())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergedPage {
    Compatible(Option<AtlasPage>),
    Conflict,
}

fn merge_pages(first: Option<AtlasPage>, second: Option<AtlasPage>) -> MergedPage {
    match (first, second) {
        (None, None) => MergedPage::Compatible(None),
        (Some(a), Some(b)) if a != b => MergedPage::Conflict,
        (Some(page), _) | (None, Some(page)) => MergedPage::Compatible(Some(page)),
    }
}

fn coalescible_pages<Sampling>(
    source: &PieceSource<Sampling>,
) -> Option<(Option<AtlasPage>, Option<AtlasPage>)> {
    let PieceSource::Brushed { mask, image } = source else {
        return None;
    };
    let ramp = match image {
        None => None,
        Some(ImageTexture::Atlas(page)) => Some(*page),
        Some(ImageTexture::Uploaded(_) | ImageTexture::External { .. }) => return None,
    };
    Some((*mask, ramp))
}

pub(super) fn adjacent_needs_share_brushing_domain<Sampling: PartialEq>(
    earlier_source: &PieceSource<Sampling>,
    later_source: &PieceSource<Sampling>,
    earlier_needs: ShaderFeatures,
    later_needs: ShaderFeatures,
) -> bool {
    if is_axis_coalescible_needs(earlier_needs) && is_axis_coalescible_needs(later_needs) {
        return false;
    }
    if let (Some((earlier_mask, earlier_ramp)), Some((later_mask, later_ramp))) = (
        coalescible_pages(earlier_source),
        coalescible_pages(later_source),
    ) {
        let MergedPage::Compatible(_mask) = merge_pages(earlier_mask, later_mask) else {
            return false;
        };
        let MergedPage::Compatible(ramp) = merge_pages(earlier_ramp, later_ramp) else {
            return false;
        };
        return ramp.is_none()
            || !earlier_needs
                .union(later_needs)
                .contains(ShaderFeature::Gradient);
    }
    earlier_source == later_source
}

impl BrushedRunState {
    pub(super) fn from_piece<Sampling>(
        source: &PieceSource<Sampling>,
        group: ShaderGroup,
        needs: ShaderFeatures,
    ) -> Option<Self> {
        let (mask, ramp) = coalescible_pages(source)?;
        Some(Self {
            mask,
            ramp,
            group,
            needs,
        })
    }

    fn bucket(self) -> BrushedBucket {
        if is_axis_coalescible(self.group) {
            BrushedBucket::AxisCoalescible
        } else {
            BrushedBucket::Exact(self.group)
        }
    }

    pub(super) fn merge(self, incoming: Self, partition: &Partition) -> Option<Self> {
        let combined_needs = self.needs.union(incoming.needs);
        let MergedPage::Compatible(mask) = merge_pages(self.mask, incoming.mask) else {
            return None;
        };
        let MergedPage::Compatible(ramp) = merge_pages(self.ramp, incoming.ramp) else {
            return None;
        };
        if ramp.is_some() && combined_needs.contains(ShaderFeature::Gradient) {
            return None;
        }
        let group = if self.group == incoming.group {
            self.group
        } else if is_axis_coalescible(self.group) && is_axis_coalescible(incoming.group) {
            let promoted = partition.group_of(combined_needs);
            if !is_axis_coalescible(promoted) {
                return None;
            }
            promoted
        } else {
            return None;
        };
        Some(Self {
            mask,
            ramp,
            group,
            needs: combined_needs,
        })
    }

    pub(super) fn textures<Sampling>(self) -> (Option<AtlasPage>, Option<ImageTexture<Sampling>>) {
        (self.mask, self.ramp.map(ImageTexture::Atlas))
    }

    pub(super) fn shading<Sampling: ExternalSamplingKey>(self) -> Shading<Sampling> {
        Shading::Built(
            brushed_kind(self.mask.is_some(), self.ramp.is_some()),
            self.group,
        )
    }
}

impl CoalescibleRuns {
    pub(super) fn candidates(
        &self,
        route: BlendRoute,
        incoming: BrushedRunState,
    ) -> Option<&[usize]> {
        self.by_bucket
            .get(&(route, incoming.bucket()))
            .map(Vec::as_slice)
    }

    pub(super) fn record(&mut self, route: BlendRoute, state: BrushedRunState, index: usize) {
        self.by_bucket
            .entry((route, state.bucket()))
            .or_default()
            .push(index);
    }

    pub(super) fn clear(&mut self) {
        self.by_bucket.clear();
    }
}

#[derive(Debug)]
pub(super) enum RunState<Sampling> {
    Coalescible {
        route: BlendRoute,
        brushed: BrushedRunState,
    },
    Exact(RunKey<Sampling>),
}

impl<Sampling: ExternalSamplingKey> RunState<Sampling> {
    pub(super) const fn route(&self) -> BlendRoute {
        match self {
            Self::Coalescible { route, .. } => *route,
            Self::Exact(key) => key.route,
        }
    }

    pub(super) fn shading(&self) -> Shading<Sampling> {
        match self {
            Self::Coalescible { brushed, .. } => brushed.shading(),
            Self::Exact(key) => key.shading,
        }
    }

    pub(super) fn into_textures(self) -> (Option<AtlasPage>, Option<ImageTexture<Sampling>>) {
        match self {
            Self::Coalescible { brushed, .. } => brushed.textures(),
            Self::Exact(key) => key.source.textures(),
        }
    }

    pub(super) fn matches_exact(&self, key: &RunKey<Sampling>) -> bool {
        matches!(self, Self::Exact(existing) if existing == key)
    }

    pub(super) const fn brushed(&self) -> Option<BrushedRunState> {
        match self {
            Self::Coalescible { brushed, .. } => Some(*brushed),
            Self::Exact(_) => None,
        }
    }
}
