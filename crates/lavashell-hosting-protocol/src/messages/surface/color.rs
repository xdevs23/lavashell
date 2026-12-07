// SPDX-License-Identifier: GPL-3.0-only

use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Primaries {
        Srgb,
        DisplayP3,
        Rec2020,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Transfer {
        Srgb,
        Linear,
        Pq,
        Hlg,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum SurfaceAlpha {
        Opaque,
        Premultiplied,
        Straight,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum YcbcrModel {
        Bt601,
        Bt709,
        Bt2020,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum YcbcrRange {
        Full,
        Narrow,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YcbcrEncoding {
    pub model: YcbcrModel,
    pub range: YcbcrRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorEncoding {
    Rgb(SurfaceAlpha),
    Ycbcr(YcbcrEncoding),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceColor {
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub encoding: ColorEncoding,
}
