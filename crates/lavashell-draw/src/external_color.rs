// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ExternalAlpha {
        Premultiplied,
        Undefined,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum SampledTransfer {
        Srgb,
        Linear,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExternalColor {
    pub alpha: ExternalAlpha,
    pub transfer: SampledTransfer,
}
