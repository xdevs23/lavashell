// SPDX-License-Identifier: GPL-3.0-only
use crate::color::{
    ColorPrimaries, HLG_PEAK_IN_WORKING_UNITS, OutputHeadroom, PQ_PEAK_IN_WORKING_UNITS,
    ToneMapping,
};
use crate::scalar::PositiveScalar;
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ExternalAlpha {
        Premultiplied,
        Straight,
        Undefined,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum SampledTransfer {
        Srgb,
        Linear,
        Pq,
        Hlg,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExternalColor {
    pub primaries: ColorPrimaries,
    pub transfer: SampledTransfer,
    pub alpha: ExternalAlpha,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExternalToneMap {
    None,
    Bt2390(ToneMapping),
    ExtendedLinear(PositiveScalar),
}

impl ExternalToneMap {
    #[must_use]
    pub fn for_surface(transfer: SampledTransfer, output_headroom: OutputHeadroom) -> Self {
        let OutputHeadroom::Bounded(target_peak) = output_headroom else {
            return Self::None;
        };
        match transfer {
            SampledTransfer::Srgb => Self::None,
            SampledTransfer::Linear => Self::ExtendedLinear(target_peak),
            SampledTransfer::Pq => {
                ToneMapping::between(PQ_PEAK_IN_WORKING_UNITS, target_peak.get())
                    .map_or(Self::None, Self::Bt2390)
            }
            SampledTransfer::Hlg => {
                ToneMapping::between(HLG_PEAK_IN_WORKING_UNITS, target_peak.get())
                    .map_or(Self::None, Self::Bt2390)
            }
        }
    }
}
