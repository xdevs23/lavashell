// SPDX-License-Identifier: GPL-3.0-only
enable dual_source_blending;

struct Placement {
    offset: vec4<i32>,
    clips: vec4<u32>,
    clip_bounds: vec4<f32>,
};

struct DrawConstants {
    viewport: vec2<f32>,
    blend: u32,
    layer_upsample: u32,
    layer_offset: vec2<i32>,
    layer_valid_min: vec2<i32>,
    layer_valid_max: vec2<i32>,
    layer_source_size: vec2<i32>,
    layer_source_origin: vec2<i32>,
    size_alignment: vec2<u32>,
};

var<push_constant> constants: DrawConstants;

fn frame_floats_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(frame_word(index));
}

fn instance_words(index: u32, field: u32) -> vec4<u32> {
    return frame_word(index * INSTANCE_WORDS + field);
}

fn instance_floats(index: u32, field: u32) -> vec4<f32> {
    return frame_floats_at(index * INSTANCE_WORDS + field);
}

fn instance_quad(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_QUAD);
}

fn instance_clip_bounds(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_CLIP_BOUNDS);
}

fn instance_color(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_COLOR);
}

fn instance_shape(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_SHAPE);
}

fn instance_clips(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_CLIPS);
}

fn instance_paint(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_PAINT);
}

fn instance_paint_x(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_PAINT_X);
}

fn instance_paint_y(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_PAINT_Y);
}

fn instance_placement(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_PLACEMENT);
}

fn paint_position(index: u32, center: vec2<f32>) -> vec2<f32> {
    let point = vec3<f32>(center, 1.0);
    return vec2<f32>(dot(instance_paint_x(index).xyz, point), dot(instance_paint_y(index).xyz, point));
}

fn placement_of(index: u32) -> Placement {
    let at = instance_placement(index).x;
    return Placement(bitcast<vec4<i32>>(frame_word(at)), frame_word(at + 1u), frame_floats_at(at + 2u));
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

struct Shaded {
    coverage: vec4<f32>,
    source: vec4<f32>,
};

struct DualOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) kept: vec4<f32>,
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

fn pixel_of(position: vec4<f32>) -> vec2<i32> {
    return vec2<i32>(floor(position.xy));
}

fn local_position(position: vec4<f32>, offset: vec2<f32>) -> vec2<f32> {
    return position.xy - offset;
}

fn layer_coarse_sample(at: vec2<i32>, edge: u32) -> vec4<f32> {
    var local = at;
    if (edge == EDGE_DECAL) {
        if (any(local < vec2<i32>(0)) || any(local >= constants.layer_source_size)) {
            return vec4<f32>(0.0);
        }
    } else {
        local = clamp(local, vec2<i32>(0), constants.layer_source_size - vec2<i32>(1));
    }
    let texel = local + constants.layer_source_origin;
    if (any(texel < constants.layer_valid_min) || any(texel >= constants.layer_valid_max)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(layer_image, texel, 0);
}

fn layer_texel(pixel: vec2<i32>) -> vec4<f32> {
    let at = pixel - constants.layer_offset;
    if (constants.layer_upsample != LAYER_UPSAMPLE_NONE) {
        if (any(constants.layer_source_size <= vec2<i32>(0))
            || any(constants.layer_valid_min >= constants.layer_valid_max))
        {
            return vec4<f32>(0.0);
        }
        let quarter = constants.layer_upsample == LAYER_UPSAMPLE_QUARTER_DECAL
            || constants.layer_upsample == LAYER_UPSAMPLE_QUARTER_CLAMP;
        let scale = select(0.5, 0.25, quarter);
        let origin = constants.layer_source_origin;
        let coord = (vec2<f32>(at) + vec2<f32>(0.5)) * scale + vec2<f32>(origin);
        let safe_min = vec2<f32>(max(origin, constants.layer_valid_min)) + vec2<f32>(0.5);
        let safe_max = vec2<f32>(min(origin + constants.layer_source_size, constants.layer_valid_max))
            - vec2<f32>(0.5);
        if (all(coord >= safe_min) && all(coord <= safe_max)) {
            let uv = coord / vec2<f32>(textureDimensions(layer_image));
            return textureSampleLevel(layer_image, linear_sampler, uv, 0.0);
        }
        let clamp_edge = constants.layer_upsample == LAYER_UPSAMPLE_CLAMP
            || constants.layer_upsample == LAYER_UPSAMPLE_QUARTER_CLAMP;
        let edge = select(EDGE_DECAL, EDGE_CLAMP, clamp_edge);
        var first: vec2<i32>;
        var t: vec2<f32>;
        if (quarter) {
            first = (at - vec2<i32>(2)) >> vec2<u32>(2u);
            t = vec2<f32>(
                UPSAMPLE4_WEIGHTS_AFTER[u32(at.x & 3)],
                UPSAMPLE4_WEIGHTS_AFTER[u32(at.y & 3)],
            );
        } else {
            first = (at - vec2<i32>(1)) >> vec2<u32>(1u);
            t = vec2<f32>(
                select(1.0 - UPSAMPLE_NEAR_WEIGHT, UPSAMPLE_NEAR_WEIGHT, (at.x & 1) == 0),
                select(1.0 - UPSAMPLE_NEAR_WEIGHT, UPSAMPLE_NEAR_WEIGHT, (at.y & 1) == 0),
            );
        }
        return layer_coarse_sample(first, edge) * ((1.0 - t.x) * (1.0 - t.y))
            + layer_coarse_sample(first + vec2<i32>(1, 0), edge) * (t.x * (1.0 - t.y))
            + layer_coarse_sample(first + vec2<i32>(0, 1), edge) * ((1.0 - t.x) * t.y)
            + layer_coarse_sample(first + vec2<i32>(1, 1), edge) * (t.x * t.y);
    }
    let texel = at + constants.layer_source_origin;
    if (all(texel >= constants.layer_valid_min) && all(texel < constants.layer_valid_max)) {
        return textureLoad(layer_image, texel, 0);
    }
    return vec4<f32>(0.0);
}

fn layer_source(fragment: LayerFragment, pixel: vec2<i32>) -> vec4<f32> {
    let layer = layer_texel(pixel);
    if (fragment.layer_mode.x == LAYER_TINTED) {
        return blend_full(BLEND_SRC_OVER, fragment.color, layer);
    }
    return layer;
}

fn covered_or_discarded(coverage: vec4<f32>) -> vec4<f32> {
    if (all(coverage <= vec4<f32>(0.0))) {
        discard;
    }
    return coverage;
}

fn shade_shape(fragment: ShapeFragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(shape_coverage(fragment)));
    return Shaded(coverage, shape_source(fragment));
}

fn shade_layer(fragment: LayerFragment) -> Shaded {
    let shape_cov = vec4<f32>(layer_coverage(fragment));
    let opacity = fragment.offset_opacity_clip.z;
    let starts_from_below = fragment.layer_mode.y == GROUP_STARTS_FROM_BELOW;
    let coverage = covered_or_discarded(select(shape_cov, shape_cov * opacity, starts_from_below));
    let layer = layer_source(fragment, pixel_of(fragment.position));
    return Shaded(coverage, select(layer * opacity, layer, starts_from_below));
}

fn dual_output(shaded: Shaded) -> DualOutput {
    var kept = vec4<f32>(0.0);
    switch constants.blend {
        case BLEND_SRC_OVER: {
            kept = vec4<f32>(1.0 - clamp(shaded.source.a, 0.0, 1.0));
        }
        case BLEND_DST_IN, BLEND_DST_ATOP: {
            kept = vec4<f32>(clamp(shaded.source.a, 0.0, 1.0));
        }
        case BLEND_MODULATE: {
            kept = vec4<f32>(shaded.source.rgb, clamp(shaded.source.a, 0.0, 1.0));
        }
        default: {}
    }
    let coverage = shaded.coverage;
    return DualOutput(shaded.source * coverage, vec4<f32>(1.0) - coverage + kept * coverage);
}

fn read_output(shaded: Shaded, pixel: vec2<i32>) -> vec4<f32> {
    let destination = textureLoad(destination_image, pixel, 0);
    let blended = blend_full(constants.blend, shaded.source, destination);
    if (all(shaded.coverage >= vec4<f32>(1.0))) {
        return blended;
    }
    return destination + (blended - destination) * shaded.coverage;
}

@fragment
fn fs_shape_over(fragment: ShapeFragment) -> @location(0) vec4<f32> {
    let coverage = shape_coverage(fragment);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return shape_source(fragment) * coverage;
}

@fragment
fn fs_shape_single(fragment: ShapeFragment) -> @location(0) vec4<f32> {
    let shaded = shade_shape(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_shape_dual(fragment: ShapeFragment) -> DualOutput {
    let shaded = shade_shape(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_shape_read(fragment: ShapeFragment) -> @location(0) vec4<f32> {
    let shaded = shade_shape(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}

@fragment
fn fs_layer_over(fragment: LayerFragment) -> @location(0) vec4<f32> {
    let shape_cov = layer_coverage(fragment);
    let opacity = fragment.offset_opacity_clip.z;
    let starts_from_below = fragment.layer_mode.y == GROUP_STARTS_FROM_BELOW;
    let coverage = select(shape_cov, shape_cov * opacity, starts_from_below);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    let layer = layer_source(fragment, pixel_of(fragment.position));
    return select(layer * opacity, layer, starts_from_below) * coverage;
}

@fragment
fn fs_layer_single(fragment: LayerFragment) -> @location(0) vec4<f32> {
    let shaded = shade_layer(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_layer_dual(fragment: LayerFragment) -> DualOutput {
    let shaded = shade_layer(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_layer_read(fragment: LayerFragment) -> @location(0) vec4<f32> {
    let shaded = shade_layer(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}

fn pixel_coverage(input: CoverageInput) -> f32 {
    if (input.shape.x == SHAPE_RECT
        && input.shape.z != 0u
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
