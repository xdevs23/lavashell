// SPDX-License-Identifier: GPL-3.0-only
use crate::color::ColorPrimaries;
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
