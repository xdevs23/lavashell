// SPDX-License-Identifier: GPL-3.0-only
use crate::host_output_encoder::encode_transfer;
use lavashell_draw::{ExternalToneMap, ToneMapping, TransferFunction};

pub(crate) fn apply_external_tone_map(tone_map: ExternalToneMap, rgb: [f64; 3]) -> [f64; 3] {
    match tone_map {
        ExternalToneMap::None => rgb,
        ExternalToneMap::Bt2390(mapping) => map_bt2390_rgb(mapping, rgb),
        ExternalToneMap::ExtendedLinear(target_peak) => map_extended_linear(rgb, target_peak.get()),
    }
}

// https://www.itu.int/pub/R-REP-BT.2390
fn compressed_peak(mapping: ToneMapping, peak: f64) -> Option<f64> {
    if peak <= 0.0 {
        return None;
    }
    let e_source = mapping.pq_source_peak();
    let knee = mapping.knee_start();
    let e1 = encode_transfer(TransferFunction::Pq, peak) / e_source;
    if e1 <= knee {
        return None;
    }
    if e1 >= 1.0 {
        return Some(mapping.target_peak());
    }
    let t = (e1 - knee) / (1.0 - knee);
    let t2 = t * t;
    let t3 = t2 * t;
    let e2 = (2.0 * t3 - 3.0 * t2 + 1.0) * knee
        + (t3 - 2.0 * t2 + t) * (1.0 - knee)
        + (-2.0 * t3 + 3.0 * t2) * mapping.normalized_target_peak();
    Some(TransferFunction::Pq.decode(e2 * e_source))
}

fn map_bt2390_rgb(mapping: ToneMapping, rgb: [f64; 3]) -> [f64; 3] {
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    let Some(mapped) = compressed_peak(mapping, peak) else {
        return rgb;
    };
    let scale = mapped / peak;
    rgb.map(|channel| channel * scale)
}

fn map_extended_linear(rgb: [f64; 3], target_peak: f64) -> [f64; 3] {
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    if peak > target_peak {
        let scale = target_peak / peak;
        rgb.map(|channel| channel * scale)
    } else {
        rgb
    }
}

#[cfg(test)]
mod tests;
