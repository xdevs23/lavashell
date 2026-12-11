// SPDX-License-Identifier: GPL-3.0-only

// https://www.w3.org/TR/WGSL/#pack2x16float-builtin
const F16_MAX: f32 = 65504.0;

fn finish_blur(color: vec4<f32>) -> vec4<f32> {
    let clamped = clamp(color, vec4<f32>(-F16_MAX), vec4<f32>(F16_MAX));
    let safe = select(vec4<f32>(0.0), clamped, color == color);
    let rounded = vec4<f32>(
        unpack2x16float(pack2x16float(safe.xy)),
        unpack2x16float(pack2x16float(safe.zw)),
    );
    let in_range = (color == color) & (abs(color) <= vec4<f32>(F16_MAX));
    return select(color, rounded, in_range);
}
