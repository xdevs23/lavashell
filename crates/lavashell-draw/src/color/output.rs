// SPDX-License-Identifier: GPL-3.0-only
use super::{ColorPrimaries, GamutMatrix, WorkingPixel, linear_to_srgb};
use crate::DrawError;
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;
use crate::scalar::whole_number_at_or_below;

// https://www.itu.int/pub/R-REP-BT.2408
pub const HDR_REFERENCE_WHITE_NITS: f64 = 203.0;
// https://webstore.iec.ch/en/publication/6168
const SCRGB_REFERENCE_WHITE_NITS: f64 = 80.0;
pub const SCRGB_WORKING_SCALE: f64 = HDR_REFERENCE_WHITE_NITS / SCRGB_REFERENCE_WHITE_NITS;

// https://www.itu.int/rec/R-REC-BT.2100
const PQ_PEAK_NITS: f64 = 10_000.0;
const PQ_M1: f64 = 2610.0 / 16384.0;
const PQ_M2: f64 = (2523.0 / 4096.0) * 128.0;
const PQ_C1: f64 = 3424.0 / 4096.0;
const PQ_C2: f64 = (2413.0 / 4096.0) * 32.0;
const PQ_C3: f64 = (2392.0 / 4096.0) * 32.0;

const BAYER_4X4: [[f64; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransferFunction {
    Srgb,
    Pq,
    ScRgb,
    Linear,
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
    DisplayP3Rgba8,
    Rec2020PqRgb10A2,
    ScRgbRgba16F,
    WorkingRgba16F,
}

impl OutputColorSpace {
    #[must_use]
    pub const fn primaries(self) -> ColorPrimaries {
        match self {
            Self::SrgbRgba8 | Self::ScRgbRgba16F => ColorPrimaries::Srgb,
            Self::DisplayP3Rgba8 => ColorPrimaries::DisplayP3,
            Self::Rec2020PqRgb10A2 | Self::WorkingRgba16F => ColorPrimaries::Rec2020,
        }
    }

    #[must_use]
    pub const fn transfer(self) -> TransferFunction {
        match self {
            Self::SrgbRgba8 | Self::DisplayP3Rgba8 => TransferFunction::Srgb,
            Self::Rec2020PqRgb10A2 => TransferFunction::Pq,
            Self::ScRgbRgba16F => TransferFunction::ScRgb,
            Self::WorkingRgba16F => TransferFunction::Linear,
        }
    }

    #[must_use]
    pub const fn format(self) -> OutputFormat {
        match self {
            Self::SrgbRgba8 | Self::DisplayP3Rgba8 => OutputFormat::Rgba8Unorm,
            Self::Rec2020PqRgb10A2 => OutputFormat::Rgb10A2Unorm,
            Self::ScRgbRgba16F | Self::WorkingRgba16F => OutputFormat::Rgba16Float,
        }
    }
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
            Ok((y as usize) * (extent.width() as usize) + (x as usize))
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
    pub fn blank_buffer(self, extent: PixelExtent) -> PixelBuffer {
        PixelBuffer {
            extent,
            storage: self.space.format().blank_storage(extent),
        }
    }

    #[must_use]
    pub fn encode_pixel(self, working: WorkingPixel, x: u32, y: u32) -> [f64; 4] {
        let alpha = working.alpha().clamp(0.0, 1.0);
        let transfer = self.space.transfer();
        let encoded = (self.working_to_output.mul_vec(working.unpremultiplied()))
            .map(|channel| transfer.encode(channel));
        let clipped = match self.space.format().code_steps() {
            Some([steps, ..]) => {
                let offset = ordered_dither_offset(x, y) / f64::from(steps);
                encoded.map(|channel| (channel + offset).clamp(0.0, 1.0))
            }
            None => encoded,
        };
        let [red, green, blue] = clipped.map(|channel| channel * alpha);
        [red, green, blue, alpha]
    }

    pub fn encode_region(
        self,
        image: &WorkingImage,
        region: &PixelRange,
        output: &mut PixelBuffer,
    ) -> Result<(), DrawError> {
        let width = output.extent.width() as usize;
        for (x, y) in region.pixels() {
            let index = (y as usize) * width + (x as usize);
            let encoded = self.encode_pixel(image.pixel(x, y), x, y);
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

fn quantize<Code: TryFrom<u32> + Copy + Default>(
    channels: [f64; 4],
    steps: [u16; 4],
) -> Result<[Code; 4], DrawError> {
    let mut codes = [Code::default(); 4];
    for ((code, value), steps) in codes.iter_mut().zip(channels).zip(steps) {
        *code = whole_number_at_or_below(
            value.clamp(0.0, 1.0) * f64::from(steps) + 0.5,
            u32::from(steps),
        )
        .and_then(|whole| Code::try_from(whole).ok())
        .ok_or(DrawError::OutsideWorkingRange { value })?;
    }
    Ok(codes)
}

pub(crate) fn ordered_dither_offset(x: u32, y: u32) -> f64 {
    let row = &BAYER_4X4[(y % 4) as usize];
    (row[(x % 4) as usize] + 0.5) / 16.0 - 0.5
}

pub(crate) fn linear_to_pq(working_linear: f64) -> f64 {
    let luminance = (working_linear * (HDR_REFERENCE_WHITE_NITS / PQ_PEAK_NITS)).clamp(0.0, 1.0);
    let powered = libm::pow(luminance, PQ_M1);
    libm::pow((PQ_C1 + PQ_C2 * powered) / (1.0 + PQ_C3 * powered), PQ_M2)
}

#[cfg(test)]
mod tests;
