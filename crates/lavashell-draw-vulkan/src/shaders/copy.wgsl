// SPDX-License-Identifier: GPL-3.0-only

@group(0) @binding(0) var source_image: texture_2d<f32>;

@fragment
fn fs_copy(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(source_image, vec2<i32>(floor(position.xy)), 0);
}
