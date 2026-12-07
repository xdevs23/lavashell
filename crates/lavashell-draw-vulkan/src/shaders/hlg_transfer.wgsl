// SPDX-License-Identifier: GPL-3.0-only

// https://www.itu.int/rec/R-REC-BT.2100
fn hlg_to_scene_linear(encoded: f32) -> f32 {
    let signal = clamp(encoded, 0.0, 1.0);
    if (signal <= 0.5) {
        return signal * signal / 3.0;
    }
    return (exp((signal - HLG_C) / HLG_A) + HLG_B) / 12.0;
}

// https://www.itu.int/rec/R-REC-BT.2100
fn hlg_displayed(scene: vec3<f32>) -> vec3<f32> {
    let luminance = max(dot(REC2020_LUMA, scene), 0.0);
    return scene * (HLG_PEAK_IN_WORKING_UNITS * pow(luminance, HLG_SYSTEM_GAMMA - 1.0));
}
