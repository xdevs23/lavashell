// SPDX-License-Identifier: GPL-3.0-only

fn mask_coverage_full_cover(
    mask_meta: vec4<u32>,
    pixel: vec2<i32>,
    mask_uv: vec2<f32>,
    mask_bounds: vec4<f32>,
) -> vec4<f32> {
    if (mask_meta.x == MASK_BILINEAR) {
        let uv = clamp(mask_uv, mask_bounds.xy, mask_bounds.zw);
        return vec4<f32>(textureSampleLevel(mask_image, linear_sampler, uv, 0.0).r);
    }
    if (mask_meta.x == MASK_AFFINE_BILINEAR) {
        if (any(mask_uv < mask_bounds.xy) || any(mask_uv > mask_bounds.zw)) {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(textureSampleLevel(mask_image, linear_sampler, mask_uv, 0.0).r);
    }
    return mask_texel_coverage_at(mask_meta.x, bitcast<vec2<i32>>(mask_meta.yz), pixel);
}

struct FullCoverVertex {
    index: u32,
    position: vec4<f32>,
    local_at: vec3<f32>,
    offset: vec2<i32>,
    shape: vec4<u32>,
    paint_x: vec4<f32>,
};

fn full_cover_vertex(corner: u32, drawn: u32) -> FullCoverVertex {
    let index = drawn_instance(drawn);
    let quad = instance_quad(index);
    let right = corner == 1u || corner == 3u || corner == 4u;
    let bottom = corner == 2u || corner == 4u || corner == 5u;
    let placement = placement_of(index);
    let offset = vec2<f32>(placement.offset.xy);
    var at = vec2<f32>(select(quad.x, quad.z, right), select(quad.y, quad.w, bottom)) + offset;
    if (placement.clips.z != 0u) {
        at = clamp(at, floor(placement.clip_bounds.xy), ceil(placement.clip_bounds.zw));
    }
    let paint_x = instance_paint_x(index);
    let local_at = vec3<f32>(at - offset, 1.0);
    let clip = at / constants.viewport * 2.0 - vec2<f32>(1.0);
    let position = vec4<f32>(clip * vec2<f32>(1.0, -CLIP_Y_OF_ROW_ZERO), 0.0, 1.0);
    return FullCoverVertex(
        index,
        position,
        local_at,
        placement.offset.xy,
        instance_shape(index),
        paint_x,
    );
}
