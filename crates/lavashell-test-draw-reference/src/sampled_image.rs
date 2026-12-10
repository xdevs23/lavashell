// SPDX-License-Identifier: GPL-3.0-only
use crate::host_output_encoder::straightened;
use crate::tone_map::apply_external_tone_map;
use lavashell_draw::{
    ColorPrimaries, DrawError, ExternalAlpha, ExternalColor, ExternalToneMap, GamutMatrix, HLG_A,
    HLG_B, HLG_C, HLG_PEAK_IN_WORKING_UNITS, HLG_SYSTEM_GAMMA, OutputHeadroom, PixelExtent,
    REC2020_LUMA, SampledTransfer, ScalarError, TransferFunction, WorkingImage, WorkingPixel,
};

#[derive(Clone, Debug, PartialEq)]
pub struct SampledImage {
    extent: PixelExtent,
    texels: Vec<[f64; 4]>,
}

struct ExternalDecoding {
    color: ExternalColor,
    working_from_source: GamutMatrix,
    tone_map: ExternalToneMap,
}

impl SampledImage {
    pub fn new(extent: PixelExtent, texels: Vec<[f64; 4]>) -> Result<Self, DrawError> {
        let expected = extent.pixel_count();
        let actual = texels.len();
        if expected == actual {
            Ok(Self { extent, texels })
        } else {
            Err(DrawError::PixelBufferLength { expected, actual })
        }
    }

    #[must_use]
    pub fn filled(extent: PixelExtent, texel: [f64; 4]) -> Self {
        Self {
            extent,
            texels: vec![texel; extent.pixel_count()],
        }
    }

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    pub fn decoded(
        &self,
        color: ExternalColor,
        output_headroom: OutputHeadroom,
    ) -> Result<WorkingImage, DrawError> {
        let decoding = ExternalDecoding::new(color, output_headroom);
        let pixels = (self.texels.iter())
            .map(|&texel| decoding.working_pixel(texel))
            .collect::<Result<_, _>>()?;
        WorkingImage::from_pixels(self.extent, pixels)
    }
}

impl ExternalDecoding {
    fn new(color: ExternalColor, output_headroom: OutputHeadroom) -> Self {
        Self {
            color,
            working_from_source: color.primaries.to_primaries(ColorPrimaries::Rec2020),
            tone_map: ExternalToneMap::for_surface(color.transfer, output_headroom),
        }
    }

    fn working_pixel(
        &self,
        [red, green, blue, sampled_alpha]: [f64; 4],
    ) -> Result<WorkingPixel, ScalarError> {
        let sampled = [red, green, blue];
        let alpha = sampled_alpha.clamp(0.0, 1.0);
        let (encoded, alpha) = match self.color.alpha {
            ExternalAlpha::Premultiplied => (straightened(sampled, alpha), alpha),
            ExternalAlpha::Straight => (sampled, alpha),
            ExternalAlpha::Undefined => (sampled, 1.0),
        };
        let transfer = self.color.transfer;
        let scene = encoded.map(|channel| scene_linear(transfer, channel));
        let working = self.working_from_source.mul_vec(scene);
        let displayed = match transfer {
            SampledTransfer::Hlg => hlg_displayed(working),
            SampledTransfer::Srgb | SampledTransfer::Linear | SampledTransfer::Pq => working,
        };
        let tone_mapped = apply_external_tone_map(self.tone_map, displayed);
        let [r, g, b] = tone_mapped.map(|channel| channel * alpha);
        WorkingPixel::new([r, g, b, alpha])
    }
}

fn scene_linear(transfer: SampledTransfer, encoded: f64) -> f64 {
    match transfer {
        SampledTransfer::Srgb => TransferFunction::Srgb.decode(encoded),
        SampledTransfer::Linear => encoded,
        SampledTransfer::Pq => TransferFunction::Pq.decode(encoded),
        SampledTransfer::Hlg => hlg_to_scene_linear(encoded),
    }
}

// https://www.itu.int/rec/R-REC-BT.2100
fn hlg_to_scene_linear(encoded: f64) -> f64 {
    let signal = encoded.clamp(0.0, 1.0);
    if signal <= 0.5 {
        signal * signal / 3.0
    } else {
        (libm::exp((signal - HLG_C) / HLG_A) + HLG_B) / 12.0
    }
}

// https://www.itu.int/rec/R-REC-BT.2100
fn hlg_displayed(scene: [f64; 3]) -> [f64; 3] {
    let luminance = (REC2020_LUMA.iter().zip(scene))
        .map(|(weight, channel)| weight * channel)
        .sum::<f64>()
        .max(0.0);
    let gain = HLG_PEAK_IN_WORKING_UNITS * libm::pow(luminance, HLG_SYSTEM_GAMMA - 1.0);
    scene.map(|channel| channel * gain)
}

#[cfg(test)]
mod tests;
