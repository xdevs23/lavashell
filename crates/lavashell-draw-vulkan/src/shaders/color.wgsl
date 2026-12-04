// SPDX-License-Identifier: GPL-3.0-only

fn unpremultiplied(pixel: vec4<f32>) -> vec3<f32> {
    let alpha = clamp(pixel.a, 0.0, 1.0);
    if (alpha > UNPREMULTIPLIED_ALPHA_FLOOR) {
        return pixel.rgb / alpha;
    }
    return vec3<f32>(0.0);
}
