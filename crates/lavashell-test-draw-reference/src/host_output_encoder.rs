// SPDX-License-Identifier: GPL-3.0-only
use crate::half_float::to_f16_bits;
use crate::last_pixel::LastPixel;
use crate::pixel_buffer::{PixelBuffer, PixelStorage, Rgb10A2Pixel};
pub(crate) use dithered_codes::DitheredSrgbCodes;
use lavashell_draw::{
    DrawError, OutputColorSpace, OutputEncoding, OutputFormat, PQ_C1, PQ_C2, PQ_C3, PQ_M1, PQ_M2,
    PQ_PEAK_IN_WORKING_UNITS, PixelExtent, PixelRange, SCRGB_WORKING_SCALE, TransferFunction,
    UNPREMULTIPLIED_ALPHA_FLOOR, WorkingImage, WorkingPixel, ordered_dither_offsets,
    whole_number_at_or_below,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostOutputEncoder {
    space: OutputColorSpace,
    encoding: OutputEncoding,
}

impl HostOutputEncoder {
    #[must_use]
    pub fn new(space: OutputColorSpace) -> Self {
        Self {
            space,
            encoding: OutputEncoding::new(space),
        }
    }

    #[must_use]
    pub const fn space(self) -> OutputColorSpace {
        self.space
    }

    #[must_use]
    pub fn blank_buffer(self, extent: PixelExtent) -> PixelBuffer {
        PixelBuffer::blank(self.space().format(), extent)
    }

    #[must_use]
    pub fn encode_pixel(self, working: WorkingPixel, x: u32, y: u32) -> [f64; 4] {
        self.written(self.dithered(self.encode_straight_pixel(working), x, y))
    }

    #[must_use]
    pub fn encode_straight_pixel(self, working: WorkingPixel) -> [f64; 4] {
        let transfer = self.space().encoder_transfer();
        let [red, green, blue] =
            (self.straight_output(working)).map(|channel| encode_transfer(transfer, channel));
        [red, green, blue, straight_alpha(working)]
    }

    pub(crate) fn straight_output(self, working: WorkingPixel) -> [f64; 3] {
        (self.encoding.working_to_output()).mul_vec(unpremultiplied(working))
    }

    pub(crate) fn writes_straight_codes(self, working: WorkingPixel) -> bool {
        write_transfer(self.space()) == TransferFunction::Linear && working.alpha() >= 1.0
    }

    #[must_use]
    pub fn encode_straight_pixel_dithered(self, working: WorkingPixel, x: u32, y: u32) -> [f64; 4] {
        self.dithered(self.encode_straight_pixel(working), x, y)
    }

    fn dithered(self, [red, green, blue, alpha]: [f64; 4], x: u32, y: u32) -> [f64; 4] {
        let [red, green, blue] = match self.space().encoder_code_steps() {
            Some([steps, ..]) => {
                let offset = ordered_dither_offset(x, y) / f64::from(steps);
                [red, green, blue].map(|channel| dithered_channel(channel, offset))
            }
            None => [red, green, blue],
        };
        [red, green, blue, alpha]
    }

    fn written(self, [red, green, blue, alpha]: [f64; 4]) -> [f64; 4] {
        let written = write_transfer(self.space());
        let [red, green, blue] =
            [red, green, blue].map(|channel| encode_transfer(written, channel * alpha));
        [red, green, blue, alpha]
    }

    pub fn encode_region(
        self,
        image: &WorkingImage,
        region: &PixelRange,
        output: &mut PixelBuffer,
    ) -> Result<(), DrawError> {
        let mut last = LastPixel::new();
        let extent = output.extent();
        for (x, y) in region.pixels() {
            let index = extent.pixel_index(x, y);
            let straight = last.derived(image.pixel(x, y), |working| {
                self.encode_straight_pixel(working)
            });
            let encoded = self.written(self.dithered(straight, x, y));
            match output.storage_mut() {
                PixelStorage::Rgba8(pixels) => {
                    pixels[index] = quantize(encoded, OutputFormat::Rgba8Unorm)?;
                }
                PixelStorage::Rgb10A2(pixels) => {
                    let codes = quantize(encoded, OutputFormat::Rgb10A2Unorm)?;
                    pixels[index] = Rgb10A2Pixel::new(codes)
                        .ok_or(DrawError::OutsideWorkingRange { value: encoded[0] })?;
                }
                PixelStorage::Rgba16F(pixels) => {
                    pixels[index] = to_f16_bits(WorkingPixel::new(encoded)?)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn straight_alpha(working: WorkingPixel) -> f64 {
    working.alpha().clamp(0.0, 1.0)
}

fn unpremultiplied(working: WorkingPixel) -> [f64; 3] {
    straightened(working.color_channels(), straight_alpha(working))
}

pub(crate) fn straightened(premultiplied: [f64; 3], alpha: f64) -> [f64; 3] {
    if alpha > UNPREMULTIPLIED_ALPHA_FLOOR {
        premultiplied.map(|channel| channel / alpha)
    } else {
        [0.0; 3]
    }
}

fn write_transfer(space: OutputColorSpace) -> TransferFunction {
    if space.encoder_transfer() == space.transfer() {
        TransferFunction::Linear
    } else {
        space.transfer()
    }
}

#[must_use]
pub fn encode_transfer(transfer: TransferFunction, linear: f64) -> f64 {
    match transfer {
        TransferFunction::Srgb => linear_to_srgb(linear),
        TransferFunction::Pq => linear_to_pq(linear),
        TransferFunction::ScRgb => linear * SCRGB_WORKING_SCALE,
        TransferFunction::Linear => linear,
    }
}

// https://www.w3.org/TR/css-color-4/#color-conversion-code
fn linear_to_srgb(linear: f64) -> f64 {
    if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * libm::pow(linear, 1.0 / 2.4) - 0.055
    }
}

fn linear_to_pq(working_linear: f64) -> f64 {
    let luminance = (working_linear / PQ_PEAK_IN_WORKING_UNITS).clamp(0.0, 1.0);
    let powered = libm::pow(luminance, PQ_M1);
    libm::pow((PQ_C1 + PQ_C2 * powered) / (1.0 + PQ_C3 * powered), PQ_M2)
}

fn quantize<Code: TryFrom<u16> + Copy + Default>(
    channels: [f64; 4],
    format: OutputFormat,
) -> Result<[Code; 4], DrawError> {
    let [first, ..] = channels;
    let steps = (format.code_steps()).ok_or(DrawError::OutsideWorkingRange { value: first })?;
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

pub(crate) fn eight_bit_code(encoded: f64) -> Option<u8> {
    nearest_output_code(encoded, u16::from(u8::MAX)).and_then(|code| u8::try_from(code).ok())
}

fn dithered_channel(channel: f64, offset: f64) -> f64 {
    (channel + offset).clamp(0.0, 1.0)
}

fn ordered_dither_offset(x: u32, y: u32) -> f64 {
    ordered_dither_offsets()[dither_cell(y)][dither_cell(x)]
}

const fn dither_cell(coordinate: u32) -> usize {
    match coordinate % 4 {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 3,
    }
}

mod code_thresholds;
mod dithered_codes;

#[cfg(test)]
mod tests;
