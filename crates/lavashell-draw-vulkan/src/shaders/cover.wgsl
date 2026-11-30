// SPDX-License-Identifier: GPL-3.0-only

@vertex
fn vs_cover(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    let at = vec2<f32>(select(-1.0, 3.0, corner == 1u), select(-1.0, 3.0, corner == 2u));
    return vec4<f32>(at, 0.0, 1.0);
}
