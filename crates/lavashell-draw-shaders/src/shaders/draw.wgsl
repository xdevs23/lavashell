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

struct Fragment {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) offset_opacity: vec3<f32>,
    @location(1) @interpolate(flat) shape: vec4<u32>,
    @location(2) @interpolate(flat) clips: vec4<u32>,
    @location(3) @interpolate(flat) placement_clips: vec4<u32>,
    @location(4) @interpolate(flat) clip_bounds: vec4<f32>,
    @location(5) @interpolate(flat) placement_clip_bounds: vec4<f32>,
    @location(6) paint_at: vec2<f32>,
    @location(7) @interpolate(flat) paint: vec4<u32>,
    @location(8) @interpolate(flat) color: vec4<f32>,
    @location(9) @interpolate(flat) index: u32,
};

struct Shaded {
    coverage: vec4<f32>,
    source: vec4<f32>,
};

struct DualOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) kept: vec4<f32>,
};

@vertex
fn vs_instance(@builtin(vertex_index) corner: u32, @builtin(instance_index) drawn: u32) -> Fragment {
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
    let paint_y = instance_paint_y(index);
    let local_at = vec3<f32>(at - offset, 1.0);
    var out: Fragment;
    let clip = at / constants.viewport * 2.0 - vec2<f32>(1.0);
    out.position = vec4<f32>(clip * vec2<f32>(1.0, -CLIP_Y_OF_ROW_ZERO), 0.0, 1.0);
    out.offset_opacity = vec3<f32>(offset, paint_x.w);
    out.shape = instance_shape(index);
    out.clips = instance_clips(index);
    out.placement_clips = placement.clips;
    out.clip_bounds = instance_clip_bounds(index);
    out.placement_clip_bounds = placement.clip_bounds;
    out.paint_at = vec2<f32>(dot(paint_x.xyz, local_at), dot(paint_y.xyz, local_at));
    out.paint = instance_paint(index);
    out.color = instance_color(index);
    out.index = index;
    return out;
}

fn pixel_of(fragment: Fragment) -> vec2<i32> {
    return vec2<i32>(floor(fragment.position.xy));
}

fn local_position(fragment: Fragment) -> vec2<f32> {
    return fragment.position.xy - fragment.offset_opacity.xy;
}

fn coverage_of(fragment: Fragment) -> f32 {
    return clamp(pixel_coverage(fragment), 0.0, 1.0);
}

fn layer_half_sample(at: vec2<i32>, edge: u32) -> vec4<f32> {
    var texel = at;
    if (edge == EDGE_DECAL) {
        if (any(texel < vec2<i32>(0)) || any(texel >= constants.layer_source_size)) {
            return vec4<f32>(0.0);
        }
    } else {
        texel = clamp(texel, vec2<i32>(0), constants.layer_source_size - vec2<i32>(1));
    }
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
        let coord = (vec2<f32>(at) + vec2<f32>(0.5)) * 0.5;
        let safe_min = vec2<f32>(max(vec2<i32>(0), constants.layer_valid_min)) + vec2<f32>(0.5);
        let safe_max = vec2<f32>(min(constants.layer_source_size, constants.layer_valid_max))
            - vec2<f32>(0.5);
        if (all(coord >= safe_min) && all(coord <= safe_max)) {
            let uv = coord / vec2<f32>(textureDimensions(layer_image));
            return textureSampleLevel(layer_image, linear_sampler, uv, 0.0);
        }
        let edge = select(EDGE_DECAL, EDGE_CLAMP, constants.layer_upsample == LAYER_UPSAMPLE_CLAMP);
        let first = (at - vec2<i32>(1)) >> vec2<u32>(1u);
        let tx = select(1.0 - UPSAMPLE_NEAR_WEIGHT, UPSAMPLE_NEAR_WEIGHT, (at.x & 1) == 0);
        let ty = select(1.0 - UPSAMPLE_NEAR_WEIGHT, UPSAMPLE_NEAR_WEIGHT, (at.y & 1) == 0);
        return layer_half_sample(first, edge) * ((1.0 - tx) * (1.0 - ty))
            + layer_half_sample(first + vec2<i32>(1, 0), edge) * (tx * (1.0 - ty))
            + layer_half_sample(first + vec2<i32>(0, 1), edge) * ((1.0 - tx) * ty)
            + layer_half_sample(first + vec2<i32>(1, 1), edge) * (tx * ty);
    }
    if (all(at >= constants.layer_valid_min) && all(at < constants.layer_valid_max)) {
        return textureLoad(layer_image, at, 0);
    }
    return vec4<f32>(0.0);
}

fn layer_source(fragment: Fragment, pixel: vec2<i32>) -> vec4<f32> {
    let layer = layer_texel(pixel);
    if (fragment.paint.z == LAYER_TINTED) {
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

fn shade_shape(fragment: Fragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment)));
    return Shaded(coverage, shape_source(fragment));
}

fn shade_layer(fragment: Fragment) -> Shaded {
    let shape_coverage = vec4<f32>(coverage_of(fragment));
    let opacity = fragment.offset_opacity.z;
    let starts_from_below = fragment.paint.w == GROUP_STARTS_FROM_BELOW;
    let coverage = covered_or_discarded(select(shape_coverage, shape_coverage * opacity, starts_from_below));
    let layer = layer_source(fragment, pixel_of(fragment));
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
fn fs_shape_over(fragment: Fragment) -> @location(0) vec4<f32> {
    let coverage = coverage_of(fragment);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return shape_source(fragment) * coverage;
}

@fragment
fn fs_shape_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_shape(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_shape_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_shape(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_shape_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_shape(fragment);
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_layer_over(fragment: Fragment) -> @location(0) vec4<f32> {
    let shape_coverage = coverage_of(fragment);
    let opacity = fragment.offset_opacity.z;
    let starts_from_below = fragment.paint.w == GROUP_STARTS_FROM_BELOW;
    let coverage = select(shape_coverage, shape_coverage * opacity, starts_from_below);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    let layer = layer_source(fragment, pixel_of(fragment));
    return select(layer * opacity, layer, starts_from_below) * coverage;
}

@fragment
fn fs_layer_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_layer(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_layer_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_layer(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_layer_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_layer(fragment);
    return read_output(shaded, pixel_of(fragment));
}

fn clipped_domain(clips: vec4<u32>, bounds: vec4<f32>, origin: vec2<f32>) -> vec4<f32> {
    let pixel = vec4<f32>(0.0, 0.0, 1.0, 1.0);
    if (clips.z == 0u) {
        return pixel;
    }
    return intersect_rects(pixel, bounds - vec4<f32>(origin, origin));
}

fn shape_domain(shape: vec4<u32>, origin: vec2<f32>) -> vec4<f32> {
    if (shape.x == SHAPE_RECT || shape.x == SHAPE_AXIS_ROUNDED_RECT || shape.x == SHAPE_AXIS_BAND) {
        return outline_bounds(shape.y, origin);
    }
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}

fn pixel_coverage(fragment: Fragment) -> f32 {
    if (fragment.shape.x == SHAPE_RECT
        && fragment.shape.z != 0u
        && fragment.clips.z == 0u
        && fragment.placement_clips.z == 0u)
    {
        return 1.0;
    }
    let device_origin = floor(fragment.position.xy);
    let origin = device_origin - fragment.offset_opacity.xy;
    let clipped = intersect_rects(
        clipped_domain(fragment.clips, fragment.clip_bounds, origin),
        clipped_domain(fragment.placement_clips, fragment.placement_clip_bounds, device_origin),
    );
    let domain = intersect_rects(clipped, shape_domain(fragment.shape, origin));
    if (is_empty_rect(domain)) {
        return 0.0;
    }
    let regions = Regions(
        fragment.shape,
        fragment.clips,
        fragment.placement_clips,
        origin,
        device_origin,
        mask_capacity(fragment.shape),
    );
    let fields = fields_over_pixel(regions, domain);
    if (fields.density <= 0.0 || is_empty_rect(fields.domain)) {
        return 0.0;
    }
    let area = covered_area(regions, fields.domain);
    if (area <= 0.0) {
        return 0.0;
    }
    return shaded_area(fragment.shape, origin, area) * fields.density;
}
