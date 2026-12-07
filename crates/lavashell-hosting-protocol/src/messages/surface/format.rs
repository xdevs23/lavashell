// SPDX-License-Identifier: GPL-3.0-only

use crate::{SurfaceAlpha, YcbcrEncoding};
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum RgbFormat {
        Rgba8,
        Rgb10A2,
        RgbaF16,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum YcbcrFormat {
        Nv12,
        P010,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceFormat {
    Rgb(RgbFormat),
    Ycbcr(YcbcrFormat),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfacePixels {
    Rgb {
        format: RgbFormat,
        alpha: SurfaceAlpha,
    },
    Ycbcr {
        format: YcbcrFormat,
        encoding: YcbcrEncoding,
    },
}
