// SPDX-License-Identifier: GPL-3.0-only
use super::transfer::{HDR_REFERENCE_WHITE_NITS, PQ_PEAK_IN_WORKING_UNITS, pq_to_linear};
use super::{ColorPrimaries, GamutMatrix, srgb_to_linear};
use crate::scalar::{PositiveScalar, UnitInterval};
use lavashell_enum_values::enum_with_values;
use std::sync::LazyLock;

// https://webstore.iec.ch/en/publication/6168
const SCRGB_REFERENCE_WHITE_NITS: f64 = 80.0;
pub const SCRGB_WORKING_SCALE: f64 = HDR_REFERENCE_WHITE_NITS / SCRGB_REFERENCE_WHITE_NITS;

const PQ_PEAK_HEADROOM: PositiveScalar = PositiveScalar::known(PQ_PEAK_IN_WORKING_UNITS);

// https://www.itu.int/rec/R-REC-BT.2100
const HLG_NOMINAL_PEAK_NITS: f64 = 1000.0;
pub const HLG_PEAK_IN_WORKING_UNITS: f64 = HLG_NOMINAL_PEAK_NITS / HDR_REFERENCE_WHITE_NITS;
pub const HLG_SYSTEM_GAMMA: f64 = 1.2;
pub const HLG_A: f64 = 0.178_832_77;
pub const HLG_B: f64 = 1.0 - 4.0 * HLG_A;
pub const HLG_C: f64 = 0.559_910_73;

const BAYER_4X4: [[f64; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum TransferFunction {
        Srgb,
        Pq,
        ScRgb,
        Linear,
    }

    pub const ALL;
}

impl TransferFunction {
    #[must_use]
    pub fn decoded_bytes(self) -> &'static [f64; 256] {
        static SRGB: LazyLock<[f64; 256]> =
            LazyLock::new(|| TransferFunction::Srgb.decode_each_byte());
        static PQ: LazyLock<[f64; 256]> = LazyLock::new(|| TransferFunction::Pq.decode_each_byte());
        static SCRGB: LazyLock<[f64; 256]> =
            LazyLock::new(|| TransferFunction::ScRgb.decode_each_byte());
        static LINEAR: LazyLock<[f64; 256]> =
            LazyLock::new(|| TransferFunction::Linear.decode_each_byte());
        match self {
            Self::Srgb => &SRGB,
            Self::Pq => &PQ,
            Self::ScRgb => &SCRGB,
            Self::Linear => &LINEAR,
        }
    }

    fn decode_each_byte(self) -> [f64; 256] {
        let mut decoded = [0.0; 256];
        for (linear, byte) in decoded.iter_mut().zip(0..=u8::MAX) {
            *linear = self.decode(UnitInterval::from_byte(byte).get());
        }
        decoded
    }

    #[must_use]
    pub fn decode(self, encoded: f64) -> f64 {
        match self {
            Self::Srgb => srgb_to_linear(encoded),
            Self::Pq => pq_to_linear(encoded),
            Self::ScRgb => encoded / SCRGB_WORKING_SCALE,
            Self::Linear => encoded,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutputFormat {
    Rgba8Unorm,
    Rgb10A2Unorm,
    Rgba16Float,
}

impl OutputFormat {
    const RGBA8_STEPS: [u16; 4] = [255; 4];
    const RGB10A2_STEPS: [u16; 4] = [1023, 1023, 1023, 3];

    #[must_use]
    pub const fn code_steps(self) -> Option<[u16; 4]> {
        match self {
            Self::Rgba8Unorm => Some(Self::RGBA8_STEPS),
            Self::Rgb10A2Unorm => Some(Self::RGB10A2_STEPS),
            Self::Rgba16Float => None,
        }
    }
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum OutputColorSpace {
        SrgbRgba8,
        SrgbRgba8EncodedOnWrite,
        DisplayP3Rgba8,
        Rec2020PqRgb10A2,
        ScRgbRgba16F,
        WorkingRgba16F,
    }

    pub const ALL;
}

impl OutputColorSpace {
    #[must_use]
    pub const fn primaries(self) -> ColorPrimaries {
        match self {
            Self::SrgbRgba8 | Self::SrgbRgba8EncodedOnWrite | Self::ScRgbRgba16F => {
                ColorPrimaries::Srgb
            }
            Self::DisplayP3Rgba8 => ColorPrimaries::DisplayP3,
            Self::Rec2020PqRgb10A2 | Self::WorkingRgba16F => ColorPrimaries::Rec2020,
        }
    }

    #[must_use]
    pub const fn transfer(self) -> TransferFunction {
        match self {
            Self::SrgbRgba8 | Self::SrgbRgba8EncodedOnWrite | Self::DisplayP3Rgba8 => {
                TransferFunction::Srgb
            }
            Self::Rec2020PqRgb10A2 => TransferFunction::Pq,
            Self::ScRgbRgba16F => TransferFunction::ScRgb,
            Self::WorkingRgba16F => TransferFunction::Linear,
        }
    }

    #[must_use]
    pub const fn format(self) -> OutputFormat {
        match self {
            Self::SrgbRgba8 | Self::SrgbRgba8EncodedOnWrite | Self::DisplayP3Rgba8 => {
                OutputFormat::Rgba8Unorm
            }
            Self::Rec2020PqRgb10A2 => OutputFormat::Rgb10A2Unorm,
            Self::ScRgbRgba16F | Self::WorkingRgba16F => OutputFormat::Rgba16Float,
        }
    }

    const fn transfer_stage(self) -> TransferStage {
        match self {
            Self::SrgbRgba8EncodedOnWrite => TransferStage::ImageWrite,
            Self::SrgbRgba8
            | Self::DisplayP3Rgba8
            | Self::Rec2020PqRgb10A2
            | Self::ScRgbRgba16F
            | Self::WorkingRgba16F => TransferStage::Encoder,
        }
    }

    #[must_use]
    pub const fn encoder_transfer(self) -> TransferFunction {
        match self.transfer_stage() {
            TransferStage::Encoder => self.transfer(),
            TransferStage::ImageWrite => TransferFunction::Linear,
        }
    }

    #[must_use]
    pub const fn encoder_code_steps(self) -> Option<[u16; 4]> {
        match self.transfer_stage() {
            TransferStage::Encoder => self.format().code_steps(),
            TransferStage::ImageWrite => None,
        }
    }

    #[must_use]
    pub const fn headroom(self) -> OutputHeadroom {
        match self {
            Self::SrgbRgba8 | Self::SrgbRgba8EncodedOnWrite | Self::DisplayP3Rgba8 => {
                OutputHeadroom::Bounded(PositiveScalar::ONE)
            }
            Self::Rec2020PqRgb10A2 => OutputHeadroom::Bounded(PQ_PEAK_HEADROOM),
            Self::ScRgbRgba16F | Self::WorkingRgba16F => OutputHeadroom::Unbounded,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutputHeadroom {
    Bounded(PositiveScalar),
    Unbounded,
}

enum TransferStage {
    Encoder,
    ImageWrite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputEncoding {
    working_to_output: GamutMatrix,
}

impl OutputEncoding {
    #[must_use]
    pub fn new(space: OutputColorSpace) -> Self {
        Self {
            working_to_output: ColorPrimaries::Rec2020.to_primaries(space.primaries()),
        }
    }

    #[must_use]
    pub const fn working_to_output(self) -> GamutMatrix {
        self.working_to_output
    }
}

fn dither_offset_of_rank(rank: f64) -> f64 {
    (rank + 0.5) / 16.0 - 0.5
}

#[must_use]
pub fn ordered_dither_offsets() -> [[f64; 4]; 4] {
    BAYER_4X4.map(|row| row.map(dither_offset_of_rank))
}

#[cfg(test)]
mod tests;
