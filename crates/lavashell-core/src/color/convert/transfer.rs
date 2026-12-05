// SPDX-License-Identifier: GPL-3.0-only

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferFunction {
    Srgb,
    Rec2020,
}

// https://www.w3.org/Graphics/Color/srgb
const SRGB_ENCODED_LINEAR_LIMIT: f64 = 0.040_45;
const SRGB_LINEAR_LIMIT: f64 = 0.003_130_8;
const SRGB_LINEAR_SLOPE: f64 = 12.92;
const SRGB_SCALE: f64 = 1.055;
const SRGB_OFFSET: f64 = 0.055;
const SRGB_EXPONENT: f64 = 2.4;

// https://www.itu.int/rec/R-REC-BT.2020
const REC2020_ALPHA: f64 = 1.099_296_826_809_44;
const REC2020_BETA: f64 = 0.018_053_968_510_807;
const REC2020_LINEAR_SLOPE: f64 = 4.5;
const REC2020_EXPONENT: f64 = 0.45;

impl TransferFunction {
    pub fn to_linear(self, encoded: f64) -> f64 {
        match self {
            Self::Srgb if encoded <= SRGB_ENCODED_LINEAR_LIMIT => {
                (1.0 / SRGB_LINEAR_SLOPE) * encoded
            }
            Self::Srgb => encoded
                .mul_add(1.0 / SRGB_SCALE, SRGB_OFFSET / SRGB_SCALE)
                .powf(SRGB_EXPONENT),
            Self::Rec2020 if encoded < REC2020_LINEAR_SLOPE * REC2020_BETA => {
                (1.0 / REC2020_LINEAR_SLOPE) * encoded
            }
            Self::Rec2020 => encoded
                .mul_add(1.0 / REC2020_ALPHA, 1.0 - 1.0 / REC2020_ALPHA)
                .powf(1.0 / REC2020_EXPONENT),
        }
    }

    pub fn to_encoded(self, linear: f64) -> f64 {
        match self {
            Self::Srgb if linear <= SRGB_LINEAR_LIMIT => SRGB_LINEAR_SLOPE * linear,
            Self::Srgb => linear.powf(1.0 / SRGB_EXPONENT) * SRGB_SCALE - SRGB_OFFSET,
            Self::Rec2020 if linear < REC2020_BETA => REC2020_LINEAR_SLOPE * linear,
            Self::Rec2020 => linear.powf(REC2020_EXPONENT) * REC2020_ALPHA - (REC2020_ALPHA - 1.0),
        }
    }
}
