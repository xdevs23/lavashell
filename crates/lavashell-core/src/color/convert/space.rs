// SPDX-License-Identifier: GPL-3.0-only
use super::Matrix;
use super::transfer::TransferFunction;
use crate::color::{Chromaticity, Gamut, GamutPrimaries};

pub struct ColorSpace {
    pub primaries: [Chromaticity; 3],
    pub transfer: TransferFunction,
    pub rgb_to_xyz: Matrix,
    pub xyz_to_rgb: Matrix,
}

// http://www.brucelindbloom.com/index.html?Eqn_ChromAdapt.html
pub const D65_WHITE: [f64; 3] = [0.950_47, 1.0, 1.088_83];

// http://www.brucelindbloom.com/index.html?Eqn_RGB_XYZ_Matrix.html
const SRGB: ColorSpace = ColorSpace {
    primaries: [
        Chromaticity { x: 0.64, y: 0.33 },
        Chromaticity { x: 0.30, y: 0.60 },
        Chromaticity { x: 0.15, y: 0.06 },
    ],
    transfer: TransferFunction::Srgb,
    rgb_to_xyz: [
        [0.412_456_4, 0.357_576_1, 0.180_437_5],
        [0.212_672_9, 0.715_152_2, 0.072_175_0],
        [0.019_333_9, 0.119_192_0, 0.950_304_1],
    ],
    xyz_to_rgb: [
        [3.240_454_2, -1.537_138_5, -0.498_531_4],
        [-0.969_266_0, 1.876_010_8, 0.041_556_0],
        [0.055_643_4, -0.204_025_9, 1.057_225_2],
    ],
};

// https://www.color.org/chardata/rgb/DisplayP3.xalter
const DISPLAY_P3: ColorSpace = ColorSpace {
    primaries: [
        Chromaticity { x: 0.680, y: 0.320 },
        Chromaticity { x: 0.265, y: 0.690 },
        Chromaticity { x: 0.150, y: 0.060 },
    ],
    transfer: TransferFunction::Srgb,
    rgb_to_xyz: [
        [0.486_632_7, 0.265_663_2, 0.198_174_2],
        [0.229_003_6, 0.691_726_7, 0.079_269_7],
        [0.000_000_0, 0.045_112_6, 1.043_717_4],
    ],
    xyz_to_rgb: [
        [2.493_180_8, -0.931_265_5, -0.402_659_7],
        [-0.829_503_1, 1.762_694_1, 0.023_625_1],
        [0.035_853_6, -0.076_189_0, 0.957_092_6],
    ],
};

// https://www.itu.int/rec/R-REC-BT.2020
const REC2020: ColorSpace = ColorSpace {
    primaries: [
        Chromaticity { x: 0.708, y: 0.292 },
        Chromaticity { x: 0.170, y: 0.797 },
        Chromaticity { x: 0.131, y: 0.046 },
    ],
    transfer: TransferFunction::Rec2020,
    rgb_to_xyz: [
        [0.637_010_2, 0.144_615_0, 0.168_844_8],
        [0.262_721_7, 0.677_989_3, 0.059_289_0],
        [0.000_000_0, 0.028_072_3, 1.060_757_7],
    ],
    xyz_to_rgb: [
        [1.716_510_7, -0.355_641_7, -0.253_345_5],
        [-0.666_693_0, 1.616_502_2, 0.015_768_8],
        [0.017_643_6, -0.042_779_8, 0.942_305_1],
    ],
};

impl Gamut {
    pub(super) fn space(self) -> &'static ColorSpace {
        match self {
            Self::Srgb => &SRGB,
            Self::DisplayP3 => &DISPLAY_P3,
            Self::Rec2020 => &REC2020,
        }
    }
}

impl ColorSpace {
    pub fn gamut_primaries(&self) -> GamutPrimaries {
        let [red, green, blue] = self.primaries;
        GamutPrimaries {
            red,
            green,
            blue,
            white: chromaticity(D65_WHITE),
        }
    }
}

pub fn chromaticity([x, y, z]: [f64; 3]) -> Chromaticity {
    let sum = x + y + z;
    Chromaticity {
        x: x / sum,
        y: y / sum,
    }
}
