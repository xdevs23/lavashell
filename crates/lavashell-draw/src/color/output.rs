// SPDX-License-Identifier: GPL-3.0-only
use super::{ColorPrimaries, GamutMatrix, LastPixel, WorkingPixel, linear_to_srgb, srgb_to_linear};
use crate::DrawError;
use crate::geometry::{PixelExtent, PixelRange, widen};
use crate::image::WorkingImage;
use crate::scalar::{UnitInterval, whole_number_at_or_below};
use lavashell_enum_values::enum_with_values;
use std::sync::LazyLock;

// https://www.itu.int/pub/R-REP-BT.2408
pub const HDR_REFERENCE_WHITE_NITS: f64 = 203.0;
// https://webstore.iec.ch/en/publication/6168
const SCRGB_REFERENCE_WHITE_NITS: f64 = 80.0;
pub const SCRGB_WORKING_SCALE: f64 = HDR_REFERENCE_WHITE_NITS / SCRGB_REFERENCE_WHITE_NITS;

// https://www.itu.int/rec/R-REC-BT.2100
const PQ_PEAK_NITS: f64 = 10_000.0;
pub const PQ_PEAK_IN_WORKING_UNITS: f64 = PQ_PEAK_NITS / HDR_REFERENCE_WHITE_NITS;
pub const PQ_M1: f64 = 2610.0 / 16384.0;
pub const PQ_M2: f64 = (2523.0 / 4096.0) * 128.0;
pub const PQ_C1: f64 = 3424.0 / 4096.0;
pub const PQ_C2: f64 = (2413.0 / 4096.0) * 32.0;
pub const PQ_C3: f64 = (2392.0 / 4096.0) * 32.0;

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
    fn encode(self, linear: f64) -> f64 {
        match self {
            Self::Srgb => linear_to_srgb(linear),
            Self::Pq => linear_to_pq(linear),
            Self::ScRgb => linear * SCRGB_WORKING_SCALE,
            Self::Linear => linear,
        }
    }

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

    fn blank_storage(self, extent: PixelExtent) -> PixelStorage {
        let count = extent.pixel_count();
        match self {
            Self::Rgba8Unorm => PixelStorage::Rgba8(vec![[0; 4]; count]),
            Self::Rgb10A2Unorm => PixelStorage::Rgb10A2(vec![Rgb10A2Pixel::default(); count]),
            Self::Rgba16Float => PixelStorage::Rgba16F(vec![[0; 4]; count]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutputColorSpace {
    SrgbRgba8,
    SrgbRgba8EncodedOnWrite,
    DisplayP3Rgba8,
    Rec2020PqRgb10A2,
    ScRgbRgba16F,
    WorkingRgba16F,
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

    const fn write_transfer(self) -> TransferFunction {
        match self.transfer_stage() {
            TransferStage::Encoder => TransferFunction::Linear,
            TransferStage::ImageWrite => self.transfer(),
        }
    }
}

enum TransferStage {
    Encoder,
    ImageWrite,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb10A2Pixel([u16; 4]);

impl Rgb10A2Pixel {
    fn new(codes: [u16; 4]) -> Option<Self> {
        (codes.iter().zip(OutputFormat::RGB10A2_STEPS))
            .all(|(&code, steps)| code <= steps)
            .then_some(Self(codes))
    }

    #[must_use]
    pub fn from_packed(packed: u32) -> Self {
        let [low, second, third, high] = packed.to_le_bytes().map(u16::from);
        Self([
            low | (second & 0x3) << 8,
            second >> 2 | (third & 0xF) << 6,
            third >> 4 | (high & 0x3F) << 4,
            high >> 6,
        ])
    }

    #[must_use]
    pub const fn codes(self) -> [u16; 4] {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PixelStorage {
    Rgba8(Vec<[u8; 4]>),
    Rgb10A2(Vec<Rgb10A2Pixel>),
    Rgba16F(Vec<[u16; 4]>),
}

impl PixelStorage {
    const fn len(&self) -> usize {
        match self {
            Self::Rgba8(pixels) => pixels.len(),
            Self::Rgb10A2(pixels) => pixels.len(),
            Self::Rgba16F(pixels) => pixels.len(),
        }
    }

    const fn format(&self) -> OutputFormat {
        match self {
            Self::Rgba8(_) => OutputFormat::Rgba8Unorm,
            Self::Rgb10A2(_) => OutputFormat::Rgb10A2Unorm,
            Self::Rgba16F(_) => OutputFormat::Rgba16Float,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelBuffer {
    extent: PixelExtent,
    storage: PixelStorage,
}

impl PixelBuffer {
    pub fn new(extent: PixelExtent, storage: PixelStorage) -> Result<Self, DrawError> {
        let (expected, actual) = (extent.pixel_count(), storage.len());
        if expected == actual {
            Ok(Self { extent, storage })
        } else {
            Err(DrawError::PixelBufferLength { expected, actual })
        }
    }

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    #[must_use]
    pub const fn storage(&self) -> &PixelStorage {
        &self.storage
    }

    fn index(&self, x: u32, y: u32) -> Result<usize, DrawError> {
        let extent = self.extent;
        if x < extent.width() && y < extent.height() {
            Ok(extent.pixel_index(x, y))
        } else {
            Err(DrawError::PixelOutsideBuffer { x, y, extent })
        }
    }

    fn wrong_format(&self, requested: OutputFormat) -> DrawError {
        DrawError::WrongPixelFormat {
            requested,
            stored: self.storage.format(),
        }
    }

    pub fn pixel_rgba8(&self, x: u32, y: u32) -> Result<[u8; 4], DrawError> {
        let index = self.index(x, y)?;
        match &self.storage {
            PixelStorage::Rgba8(pixels) => Ok(pixels[index]),
            PixelStorage::Rgb10A2(_) | PixelStorage::Rgba16F(_) => {
                Err(self.wrong_format(OutputFormat::Rgba8Unorm))
            }
        }
    }

    pub fn pixel_rgb10a2(&self, x: u32, y: u32) -> Result<Rgb10A2Pixel, DrawError> {
        let index = self.index(x, y)?;
        match &self.storage {
            PixelStorage::Rgb10A2(pixels) => Ok(pixels[index]),
            PixelStorage::Rgba8(_) | PixelStorage::Rgba16F(_) => {
                Err(self.wrong_format(OutputFormat::Rgb10A2Unorm))
            }
        }
    }

    pub fn pixel_rgba16f(&self, x: u32, y: u32) -> Result<[u16; 4], DrawError> {
        let index = self.index(x, y)?;
        match &self.storage {
            PixelStorage::Rgba16F(pixels) => Ok(pixels[index]),
            PixelStorage::Rgba8(_) | PixelStorage::Rgb10A2(_) => {
                Err(self.wrong_format(OutputFormat::Rgba16Float))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputEncoding {
    space: OutputColorSpace,
    working_to_output: GamutMatrix,
}

impl OutputEncoding {
    #[must_use]
    pub fn new(space: OutputColorSpace) -> Self {
        Self {
            space,
            working_to_output: ColorPrimaries::Rec2020.to_primaries(space.primaries()),
        }
    }

    #[must_use]
    pub const fn space(self) -> OutputColorSpace {
        self.space
    }

    #[must_use]
    pub const fn working_to_output(self) -> GamutMatrix {
        self.working_to_output
    }

    #[must_use]
    pub fn blank_buffer(self, extent: PixelExtent) -> PixelBuffer {
        PixelBuffer {
            extent,
            storage: self.space.format().blank_storage(extent),
        }
    }

    #[must_use]
    pub fn encode_pixel(self, working: WorkingPixel, x: u32, y: u32) -> [f64; 4] {
        self.written(self.dithered(self.encode_straight_pixel(working), x, y))
    }

    #[must_use]
    pub fn encode_straight_pixel(self, working: WorkingPixel) -> [f64; 4] {
        let transfer = self.space.encoder_transfer();
        let [red, green, blue] = (self.working_to_output.mul_vec(working.unpremultiplied()))
            .map(|channel| transfer.encode(channel));
        [red, green, blue, working.alpha().clamp(0.0, 1.0)]
    }

    #[must_use]
    pub fn encode_straight_pixel_dithered(self, working: WorkingPixel, x: u32, y: u32) -> [f64; 4] {
        self.dithered(self.encode_straight_pixel(working), x, y)
    }

    fn dithered(self, [red, green, blue, alpha]: [f64; 4], x: u32, y: u32) -> [f64; 4] {
        let [red, green, blue] = match self.space.encoder_code_steps() {
            Some([steps, ..]) => {
                let offset = ordered_dither_offset(x, y) / f64::from(steps);
                [red, green, blue].map(|channel| (channel + offset).clamp(0.0, 1.0))
            }
            None => [red, green, blue],
        };
        [red, green, blue, alpha]
    }

    fn written(self, [red, green, blue, alpha]: [f64; 4]) -> [f64; 4] {
        let written = self.space.write_transfer();
        let [red, green, blue] = [red, green, blue].map(|channel| written.encode(channel * alpha));
        [red, green, blue, alpha]
    }

    pub fn encode_region(
        self,
        image: &WorkingImage,
        region: &PixelRange,
        output: &mut PixelBuffer,
    ) -> Result<(), DrawError> {
        let mut last = LastPixel::new();
        for (x, y) in region.pixels() {
            let index = output.extent.pixel_index(x, y);
            let straight = last.derived(image.pixel(x, y), |working| {
                self.encode_straight_pixel(working)
            });
            let encoded = self.written(self.dithered(straight, x, y));
            match &mut output.storage {
                PixelStorage::Rgba8(pixels) => {
                    pixels[index] = quantize(encoded, OutputFormat::RGBA8_STEPS)?;
                }
                PixelStorage::Rgb10A2(pixels) => {
                    let codes = quantize(encoded, OutputFormat::RGB10A2_STEPS)?;
                    pixels[index] = Rgb10A2Pixel::new(codes)
                        .ok_or(DrawError::OutsideWorkingRange { value: encoded[0] })?;
                }
                PixelStorage::Rgba16F(pixels) => {
                    pixels[index] = WorkingPixel::from_channels(encoded).to_f16_bits()?;
                }
            }
        }
        Ok(())
    }
}

fn quantize<Code: TryFrom<u16> + Copy + Default>(
    channels: [f64; 4],
    steps: [u16; 4],
) -> Result<[Code; 4], DrawError> {
    let mut codes = [Code::default(); 4];
    for ((code, value), steps) in codes.iter_mut().zip(channels).zip(steps) {
        *code = nearest_output_code(value, steps)
            .and_then(|whole| Code::try_from(whole).ok())
            .ok_or(DrawError::OutsideWorkingRange { value })?;
    }
    Ok(codes)
}

#[must_use]
pub fn nearest_output_code(encoded: f64, steps: u16) -> Option<u16> {
    whole_number_at_or_below(
        encoded.clamp(0.0, 1.0) * f64::from(steps) + 0.5,
        u32::from(steps),
    )
    .and_then(|whole| u16::try_from(whole).ok())
}

fn dither_offset_of_rank(rank: f64) -> f64 {
    (rank + 0.5) / 16.0 - 0.5
}

pub(crate) fn ordered_dither_offset(x: u32, y: u32) -> f64 {
    let row = &BAYER_4X4[widen(y % 4)];
    dither_offset_of_rank(row[widen(x % 4)])
}

#[must_use]
pub fn ordered_dither_offsets() -> [[f64; 4]; 4] {
    BAYER_4X4.map(|row| row.map(dither_offset_of_rank))
}

pub(crate) fn linear_to_pq(working_linear: f64) -> f64 {
    let luminance = (working_linear / PQ_PEAK_IN_WORKING_UNITS).clamp(0.0, 1.0);
    let powered = libm::pow(luminance, PQ_M1);
    libm::pow((PQ_C1 + PQ_C2 * powered) / (1.0 + PQ_C3 * powered), PQ_M2)
}

fn pq_to_linear(encoded: f64) -> f64 {
    let powered = libm::pow(encoded.clamp(0.0, 1.0), 1.0 / PQ_M2);
    let luminance = libm::pow(
        (powered - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * powered),
        1.0 / PQ_M1,
    );
    luminance * PQ_PEAK_IN_WORKING_UNITS
}

#[cfg(test)]
mod tests;
