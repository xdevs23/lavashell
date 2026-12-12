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

fn instance_color(index: u32) -> vec4<f32> {
    return instance_floats(index, INSTANCE_COLOR);
}

fn instance_shape(index: u32) -> vec4<u32> {
    return instance_words(index, INSTANCE_SHAPE);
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

struct QuadVertex {
    index: u32,
    position: vec4<f32>,
    local_at: vec3<f32>,
    placement: Placement,
    shape: vec4<u32>,
    paint_x: vec4<f32>,
};

fn quad_vertex(corner: u32, drawn: u32) -> QuadVertex {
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
    return QuadVertex(index, position, local_at, placement, instance_shape(index), paint_x);
}

struct Shaded {
    coverage: vec4<f32>,
    source: vec4<f32>,
};

struct DualOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) kept: vec4<f32>,
};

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
    if (layer_tint_mode(fragment) == LAYER_TINTED) {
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
    let opacity = layer_opacity(fragment);
    let starts_from_below = layer_group_mode(fragment) == GROUP_STARTS_FROM_BELOW;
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
    let opacity = layer_opacity(fragment);
    let starts_from_below = layer_group_mode(fragment) == GROUP_STARTS_FROM_BELOW;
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
