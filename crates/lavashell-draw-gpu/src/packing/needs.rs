// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_shaders::records::Words;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use lavashell_draw_shaders::{ShaderFeature, ShaderFeatures};
use lavashell_enum_values::FlagSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PieceNeeds {
    features: ShaderFeatures,
    regions: u32,
}

impl PieceNeeds {
    pub(super) fn regions(feature: ShaderFeature, regions: u32) -> Self {
        Self {
            features: ShaderFeatures::new([feature]),
            regions,
        }
    }

    pub(super) fn feature(feature: ShaderFeature) -> Self {
        Self::regions(feature, 0)
    }

    pub(super) fn partial_coverage() -> Self {
        Self::feature(ShaderFeature::PartialCoverage)
    }

    pub(super) fn for_box_clip(has_box_clip: bool) -> Self {
        if has_box_clip {
            Self::partial_coverage()
        } else {
            Self::default()
        }
    }

    pub(super) fn for_rect_shape(shape: Words) -> Self {
        if shape[0] == ShapeKind::Rect.code() && shape[2] == 0 {
            Self::partial_coverage()
        } else {
            Self::default()
        }
    }

    pub(super) fn has_curved_clips(self) -> bool {
        self.regions > 0
            || self.features.without(ShaderFeature::PartialCoverage) != ShaderFeatures::default()
    }

    pub(super) fn and(self, other: Self) -> Self {
        Self {
            features: self.features.union(other.features),
            regions: self.regions.saturating_add(other.regions),
        }
    }

    pub(super) fn clipped(self) -> Self {
        if self.regions == 0 {
            return self;
        }
        Self {
            features: self.features.with(ShaderFeature::Clips),
            regions: self.regions,
        }
    }

    pub(super) fn shader_features(self) -> ShaderFeatures {
        let crossed = if self.regions > 1 {
            self.features.with(ShaderFeature::Crossings)
        } else {
            self.features
        };
        crossed.closed()
    }
}

#[cfg(test)]
mod tests;
