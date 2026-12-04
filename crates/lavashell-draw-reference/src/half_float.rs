// SPDX-License-Identifier: GPL-3.0-only
use half::f16;
use lavashell_draw::{
    DrawError, PixelExtent, ScalarError, UnitInterval, WorkingImage, WorkingPixel,
};
use std::array;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HalfFloatRounding {
    NearestEven,
    TowardZero,
}

impl HalfFloatRounding {
    pub(crate) fn quantize_pixel(self, pixel: WorkingPixel) -> Result<WorkingPixel, DrawError> {
        let nearest = to_f16_bits(pixel)?;
        let channels = pixel.channels();
        Ok(from_f16_bits(array::from_fn(|channel| {
            self.bits(nearest[channel], channels[channel])
        }))?)
    }

    pub(crate) fn quantize_coverage(
        self,
        covered: UnitInterval,
    ) -> Result<UnitInterval, DrawError> {
        let value = covered.get();
        let nearest = f16::from_f64(value).to_bits();
        UnitInterval::new(f16::from_bits(self.bits(nearest, value)).to_f64())
    }

    fn bits(self, nearest: u16, value: f64) -> u16 {
        let away_from_zero = f16::from_bits(nearest).to_f64().abs() > value.abs();
        match self {
            Self::TowardZero if away_from_zero => nearest - 1,
            Self::NearestEven | Self::TowardZero => nearest,
        }
    }
}

#[must_use]
pub fn f16_channels(bits: [u16; 4]) -> [f64; 4] {
    bits.map(|bit| f16::from_bits(bit).to_f64())
}

pub fn from_f16_bits(bits: [u16; 4]) -> Result<WorkingPixel, ScalarError> {
    WorkingPixel::new(f16_channels(bits))
}

pub fn to_f16_bits(pixel: WorkingPixel) -> Result<[u16; 4], DrawError> {
    let mut texels = [[0; 4]];
    WorkingImage::from_pixels(PixelExtent::new(1, 1)?, vec![pixel])?
        .write_f16_texels(&mut texels)?;
    let [bits] = texels;
    Ok(bits)
}
