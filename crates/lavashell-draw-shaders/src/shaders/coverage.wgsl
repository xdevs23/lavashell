// SPDX-License-Identifier: GPL-3.0-only

fn instance_clip_bounds(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_CLIP_BOUNDS);
}

fn instance_clips(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_CLIPS);
}

fn mask_coverage_interpolated(
    shape: vec4<u32>,
    position: vec2<f32>,
    mask_uv: vec2<f32>,
    mask_bounds: vec4<f32>,
) -> vec4<f32> {
    if (shape.w == MASK_BILINEAR) {
        let uv = clamp(mask_uv, mask_bounds.xy, mask_bounds.zw);
        return vec4<f32>(textureSampleLevel(mask_image, linear_sampler, uv, 0.0).r);
    }
    if (shape.w == MASK_AFFINE_BILINEAR) {
        if (any(mask_uv < mask_bounds.xy) || any(mask_uv > mask_bounds.zw)) {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(textureSampleLevel(mask_image, linear_sampler, mask_uv, 0.0).r);
    }
    return mask_texel_coverage(shape, position);
}

struct InstanceVertex {
    index: u32,
    position: vec4<f32>,
    local_at: vec3<f32>,
    offset_opacity_clip: vec4<f32>,
    shape: vec4<u32>,
    box_clip_bounds: vec4<f32>,
    clips: vec4<u32>,
    placement_clips: vec4<u32>,
    paint_x: vec4<f32>,
};

fn instance_vertex(corner: u32, drawn: u32) -> InstanceVertex {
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
    let clips = instance_clips(index);
    let has_local_clip = clips.z != 0u;
    let has_placement_clip = placement.clips.z != 0u;
    let local_in_device = instance_clip_bounds(index) + vec4<f32>(offset, offset);
    let box_clip_bounds = select(
        local_in_device,
        select(
            placement.clip_bounds,
            intersect_rects(local_in_device, placement.clip_bounds),
            has_local_clip,
        ),
        has_placement_clip,
    );
    return InstanceVertex(
        index,
        position,
        local_at,
        vec4<f32>(offset, paint_x.w, select(0.0, 1.0, has_local_clip || has_placement_clip)),
        instance_shape(index),
        box_clip_bounds,
        clips,
        placement.clips,
        paint_x,
    );
}

fn pixel_coverage(input: CoverageInput) -> f32 {
    if ((input.shape.x == SHAPE_GLYPH
        || input.shape.x == SHAPE_INSIDE_CLIPS
        || (input.shape.x == SHAPE_RECT && input.shape.z != 0u))
        && !input.has_box_clip)
    {
        return 1.0;
    }
    let device_origin = floor(input.position);
    let origin = device_origin - input.offset;
    var clipped = vec4<f32>(0.0, 0.0, 1.0, 1.0);
    if (input.has_box_clip) {
        clipped = intersect_rects(clipped, input.box_clip_bounds - vec4<f32>(device_origin, device_origin));
    }
    let domain = intersect_rects(clipped, shape_domain(input.shape, origin));
    if (is_empty_rect(domain)) {
        return 0.0;
    }
    let regions = make_regions(input, origin, device_origin);
    let fields = fields_over_pixel(regions, domain);
    if (fields.density <= 0.0 || is_empty_rect(fields.domain)) {
        return 0.0;
    }
    let area = covered_area(regions, fields.domain);
    if (area <= 0.0) {
        return 0.0;
    }
    return shaded_area(input.shape, origin, area) * fields.density;
}
