// SPDX-License-Identifier: GPL-3.0-only

fn instance_clip_bounds(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_CLIP_BOUNDS);
}

fn instance_clips(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_CLIPS);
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
    let base = quad_vertex(corner, drawn);
    let offset = vec2<f32>(base.placement.offset.xy);
    let clips = instance_clips(base.index);
    let has_local_clip = clips.z != 0u;
    let has_placement_clip = base.placement.clips.z != 0u;
    let local_in_device = instance_clip_bounds(base.index) + vec4<f32>(offset, offset);
    let box_clip_bounds = select(
        local_in_device,
        select(
            base.placement.clip_bounds,
            intersect_rects(local_in_device, base.placement.clip_bounds),
            has_local_clip,
        ),
        has_placement_clip,
    );
    return InstanceVertex(
        base.index,
        base.position,
        base.local_at,
        vec4<f32>(offset, base.paint_x.w, select(0.0, 1.0, has_local_clip || has_placement_clip)),
        base.shape,
        box_clip_bounds,
        clips,
        base.placement.clips,
        base.paint_x,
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
