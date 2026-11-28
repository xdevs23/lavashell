// SPDX-License-Identifier: GPL-3.0-only

struct BlurConstants {
    source_offset: vec2<i32>,
    source_size: vec2<i32>,
    valid_min: vec2<i32>,
    valid_max: vec2<i32>,
    edge: u32,
    first_weight: u32,
    radius: u32,
};

@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> paint_words: array<vec4<u32>>;

var<push_constant> blur: BlurConstants;

fn paint_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(paint_words[index]);
}

@vertex
fn vs_cover(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    let at = vec2<f32>(select(-1.0, 3.0, corner == 1u), select(-1.0, 3.0, corner == 2u));
    return vec4<f32>(at, 0.0, 1.0);
}

fn sample_source(x: i32, y: i32) -> vec4<f32> {
    var at = vec2<i32>(x, y);
    if (blur.edge == EDGE_DECAL) {
        if (any(at < vec2<i32>(0)) || any(at >= blur.source_size)) {
            return vec4<f32>(0.0);
        }
    } else {
        at = clamp(at, vec2<i32>(0), blur.source_size - vec2<i32>(1));
    }
    let texel = at + blur.source_offset;
    if (any(texel < blur.valid_min) || any(texel >= blur.valid_max)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(source_image, texel, 0);
}

fn destination(position: vec4<f32>) -> vec2<i32> {
    return vec2<i32>(floor(position.xy));
}

fn downsample(base: vec2<i32>, step: vec2<i32>) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var tap = 0u; tap < 4u; tap++) {
        let weighted = DOWNSAMPLE_TAPS[tap];
        let at = base + step * i32(weighted.x);
        sum += sample_source(at.x, at.y) * weighted.y;
    }
    return sum;
}

fn convolve(at: vec2<i32>, step: vec2<i32>) -> vec4<f32> {
    let radius = i32(blur.radius);
    var sum = vec4<f32>(0.0);
    for (var tap = 0; tap <= 2 * radius; tap++) {
        let tap_texel = at + step * (tap - radius);
        sum += sample_source(tap_texel.x, tap_texel.y) * paint_at(blur.first_weight + u32(tap)).x;
    }
    return sum;
}

@fragment
fn fs_downsample_rows(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = destination(position);
    return downsample(vec2<i32>(2 * at.x, at.y), vec2<i32>(1, 0));
}

@fragment
fn fs_downsample_columns(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = destination(position);
    return downsample(vec2<i32>(at.x, 2 * at.y), vec2<i32>(0, 1));
}

@fragment
fn fs_convolve_rows(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return convolve(destination(position), vec2<i32>(1, 0));
}

@fragment
fn fs_convolve_columns(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return convolve(destination(position), vec2<i32>(0, 1));
}

fn upsample_weight_after(index: i32) -> f32 {
    let near = UPSAMPLE_NEAR_WEIGHT;
    return select(1.0 - near, near, index % 2 == 0);
}

@fragment
fn fs_upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = destination(position);
    let first = (at - vec2<i32>(1)) >> vec2<u32>(1u);
    let tx = upsample_weight_after(at.x);
    let ty = upsample_weight_after(at.y);
    return sample_source(first.x, first.y) * ((1.0 - tx) * (1.0 - ty))
        + sample_source(first.x + 1, first.y) * (tx * (1.0 - ty))
        + sample_source(first.x, first.y + 1) * ((1.0 - tx) * ty)
        + sample_source(first.x + 1, first.y + 1) * (tx * ty);
}
