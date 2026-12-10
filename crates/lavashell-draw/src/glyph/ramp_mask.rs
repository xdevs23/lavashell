// SPDX-License-Identifier: GPL-3.0-only
use super::mask_keys::{AtlasMaskKey, canonical_bits};
use super::{GlyphMask, GlyphMaskPixels};
use crate::DrawError;
use crate::color::{InterpolationSpace, WorkingPixel, write_f16_texels};
use crate::geometry::PixelExtent;
use crate::gradient::{GradientStop, GradientStops};
use crate::scalar::whole_number_at_or_below;
use half::f16;
use std::sync::Arc;

pub const RAMP_SAMPLES: u32 = 256;
const MAX_F16: f64 = f16::MAX.to_f64_const();
const MAX_RAMP_CHANNEL_ERROR: f64 = f16::EPSILON.to_f64_const() * 0.75;
// https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#limits-subTexelPrecisionBits
const MIN_SUBTEXEL_WEIGHT_ERROR: f64 = 1.0 / 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RampStopKey {
    position_bits: u64,
    rgba_bits: [u64; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RampMaskKey {
    interpolation: InterpolationSpace,
    stops: Arc<[RampStopKey]>,
}

#[derive(Clone, Debug)]
pub struct RampMaskSpec<'spec> {
    key: RampMaskKey,
    stops: &'spec GradientStops,
    interpolation: InterpolationSpace,
}

fn fits_f16(pixel: WorkingPixel) -> bool {
    pixel
        .channels()
        .iter()
        .all(|&channel| channel.is_finite() && channel.abs() <= MAX_F16)
}

fn stop_key(stop: GradientStop) -> RampStopKey {
    let [red, green, blue] = stop.color().rgb().channels();
    let alpha = stop.color().alpha().get();
    RampStopKey {
        position_bits: canonical_bits(stop.position().get()),
        rgba_bits: [red, green, blue, alpha].map(canonical_bits),
    }
}

fn decoded_texel(texel: [u16; 4]) -> [f64; 4] {
    texel.map(|bits| f16::from_bits(bits).to_f64())
}

fn within_ramp_tolerance(texels: &[[u16; 4]], t: f64, exact: WorkingPixel) -> bool {
    let last = RAMP_SAMPLES - 1;
    let scaled = t.clamp(0.0, 1.0) * f64::from(last);
    let low_u32 = whole_number_at_or_below(scaled, last - 1).unwrap_or(last - 1);
    let Ok(low) = usize::try_from(low_u32) else {
        return false;
    };
    let frac = scaled - f64::from(low_u32);
    let first = decoded_texel(texels[low]);
    let second = decoded_texel(texels[low + 1]);
    (exact.channels().into_iter().enumerate()).all(|(channel, target)| {
        let delta = second[channel] - first[channel];
        let sampled = first[channel] + delta * frac;
        let hardware_quantization = delta.abs() * MIN_SUBTEXEL_WEIGHT_ERROR;
        let bound = MAX_RAMP_CHANNEL_ERROR * target.abs().max(1.0);
        (sampled - target).abs() + hardware_quantization <= bound
    })
}

impl RampMaskKey {
    #[must_use]
    pub fn of(stops: &GradientStops, interpolation: InterpolationSpace) -> Option<Self> {
        if stops.iter().nth(1).is_none()
            || !stops
                .iter()
                .all(|stop| fits_f16(stop.color().to_premultiplied()))
        {
            return None;
        }
        Some(Self {
            interpolation,
            stops: stops.iter().map(stop_key).collect(),
        })
    }
}

impl<'spec> RampMaskSpec<'spec> {
    #[must_use]
    pub fn of(stops: &'spec GradientStops, interpolation: InterpolationSpace) -> Option<Self> {
        let key = RampMaskKey::of(stops, interpolation)?;
        Some(Self {
            key,
            stops,
            interpolation,
        })
    }

    #[must_use]
    pub const fn ramp_key(&self) -> &RampMaskKey {
        &self.key
    }

    #[must_use]
    pub fn key(&self) -> AtlasMaskKey {
        AtlasMaskKey::Ramp(self.key.clone())
    }

    pub fn rasterize(&self) -> Result<Option<GlyphMask>, DrawError> {
        let extent = PixelExtent::new(RAMP_SAMPLES, 1)?;
        let last = f64::from(RAMP_SAMPLES - 1);
        let mut samples = Vec::with_capacity(extent.pixel_count());
        for sample in 0..RAMP_SAMPLES {
            let pixel = self
                .stops
                .color_at(f64::from(sample) / last, self.interpolation);
            if !fits_f16(pixel) {
                return Ok(None);
            }
            samples.push(pixel);
        }
        let mut texels = vec![[0_u16; 4]; extent.pixel_count()];
        write_f16_texels(&samples, &mut texels)?;
        for sample in 0..RAMP_SAMPLES - 1 {
            let midpoint = (f64::from(sample) + 0.5) / last;
            let exact = self.stops.color_at(midpoint, self.interpolation);
            if !within_ramp_tolerance(&texels, midpoint, exact) {
                return Ok(None);
            }
        }
        for stop in self.stops.iter() {
            let at = stop.position().get();
            let exact = self.stops.color_at(at, self.interpolation);
            if !within_ramp_tolerance(&texels, at, exact) {
                return Ok(None);
            }
        }
        GlyphMask::new(0, 0, extent, GlyphMaskPixels::Rgba16F(texels)).map(Some)
    }
}

#[cfg(test)]
mod tests;
