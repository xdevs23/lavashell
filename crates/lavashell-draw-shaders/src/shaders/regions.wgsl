// SPDX-License-Identifier: GPL-3.0-only
const BITS_IN_A_WORD: u32 = 32u;

struct Regions {
    shape: vec4<u32>,
    clips: vec4<u32>,
    placement_clips: vec4<u32>,
    origin: vec2<f32>,
    device_origin: vec2<f32>,
    mask_capacity: u32,
};

struct FieldsOverPixel {
    domain: vec4<f32>,
    density: f32,
};

fn intersect_rects(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(max(a.xy, b.xy), min(a.zw, b.zw));
}

fn is_empty_rect(rect: vec4<f32>) -> bool {
    return rect.z <= rect.x || rect.w <= rect.y;
}

fn outline_bounds(outline: u32, origin: vec2<f32>) -> vec4<f32> {
    return frame_floats_at(outline) - vec4<f32>(origin, origin);
}

fn mask_capacity(shape: vec4<u32>) -> u32 {
    return select(BITS_IN_A_WORD, BITS_IN_A_WORD - 1u, shape.x == SHAPE_RECT);
}

fn domain_area(domain: vec4<f32>) -> f32 {
    return (domain.z - domain.x) * (domain.w - domain.y);
}
