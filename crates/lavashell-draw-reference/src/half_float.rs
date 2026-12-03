// SPDX-License-Identifier: GPL-3.0-only
use half::f16;
use lavashell_draw::{DrawError, ScalarError, UnitInterval, WorkingPixel};
use std::array;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HalfFloatRounding {
    NearestEven,
    TowardZero,
}

impl HalfFloatRounding {
    pub(crate) fn quantize_pixel(self, pixel: WorkingPixel) -> Result<WorkingPixel, ScalarError> {
        let nearest = pixel.to_f16_bits()?;
        let channels = pixel.channels();
        Ok(WorkingPixel::from_f16_bits(array::from_fn(|channel| {
            self.bits(nearest[channel], channels[channel])
        })))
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
