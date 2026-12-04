// SPDX-License-Identifier: GPL-3.0-only
enable dual_source_blending;

struct Instance {
    quad: vec4<f32>,
    clip_bounds: vec4<f32>,
    color: vec4<f32>,
    shape: vec4<u32>,
    clips: vec4<u32>,
    paint: vec4<u32>,
    paint_x: vec4<f32>,
    paint_y: vec4<f32>,
    placement: vec4<u32>,
};

struct Placement {
    offset: vec4<i32>,
    clips: vec4<u32>,
    clip_bounds: vec4<f32>,
};

struct DrawConstants {
    viewport: vec2<f32>,
    blend: u32,
    layer_offset: vec2<i32>,
    layer_valid_min: vec2<i32>,
    layer_valid_max: vec2<i32>,
};

@group(0) @binding(0) var<storage, read> instances: array<Instance>;
@group(0) @binding(1) var<storage, read> outline_words: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read> paint_words: array<vec4<u32>>;
@group(0) @binding(3) var<storage, read> instance_order: array<u32>;
@group(1) @binding(0) var layer_image: texture_2d<f32>;
@group(1) @binding(1) var destination_image: texture_2d<f32>;

var<push_constant> constants: DrawConstants;

fn outline_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(outline_words[index]);
}

fn paint_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(paint_words[index]);
}

fn placement_of(instance: Instance) -> Placement {
    let at = instance.placement.x;
    return Placement(bitcast<vec4<i32>>(outline_words[at]), outline_words[at + 1u], outline_at(at + 2u));
}

struct Fragment {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) index: u32,
    @location(1) @interpolate(flat) offset: vec2<f32>,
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
    let index = instance_order[drawn];
    let instance = instances[index];
    let quad = instance.quad;
    let right = corner == 1u || corner == 3u || corner == 4u;
    let bottom = corner == 2u || corner == 4u || corner == 5u;
    let placement = placement_of(instance);
    let offset = vec2<f32>(placement.offset.xy);
    var at = vec2<f32>(select(quad.x, quad.z, right), select(quad.y, quad.w, bottom)) + offset;
    if (placement.clips.z != 0u) {
        at = clamp(at, floor(placement.clip_bounds.xy), ceil(placement.clip_bounds.zw));
    }
    var out: Fragment;
    out.position = vec4<f32>(at / constants.viewport * 2.0 - vec2<f32>(1.0), 0.0, 1.0);
    out.index = index;
    out.offset = offset;
    return out;
}

fn pixel_of(fragment: Fragment) -> vec2<i32> {
    return vec2<i32>(floor(fragment.position.xy));
}

fn local_position(fragment: Fragment) -> vec2<f32> {
    return fragment.position.xy - fragment.offset;
}

fn local_pixel(fragment: Fragment) -> vec2<i32> {
    return vec2<i32>(floor(local_position(fragment)));
}

fn coverage_of(instance: Instance, fragment: Fragment) -> f32 {
    return clamp(pixel_coverage(instance, floor(fragment.position.xy), fragment.offset), 0.0, 1.0);
}

fn shape_source(instance: Instance, center: vec2<f32>) -> vec4<f32> {
    switch instance.paint.x {
        case BRUSH_GRADIENT: {
            let point = vec3<f32>(center, 1.0);
            let at = vec2<f32>(dot(instance.paint_x.xyz, point), dot(instance.paint_y.xyz, point));
            return evaluate_gradient(instance.paint.y, at) * instance.paint_x.w;
        }
        default: {
            return instance.color * instance.paint_x.w;
        }
    }
}

fn layer_texel(pixel: vec2<i32>) -> vec4<f32> {
    let at = pixel - constants.layer_offset;
    if (all(at >= constants.layer_valid_min) && all(at < constants.layer_valid_max)) {
        return textureLoad(layer_image, at, 0);
    }
    return vec4<f32>(0.0);
}

fn layer_source(instance: Instance, pixel: vec2<i32>) -> vec4<f32> {
    let layer = layer_texel(pixel);
    if (instance.paint.z == LAYER_TINTED) {
        return blend_full(BLEND_SRC_OVER, instance.color, layer);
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
    let instance = instances[fragment.index];
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(instance, fragment)));
    return Shaded(coverage, shape_source(instance, local_position(fragment)));
}

fn shade_layer(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    let opacity = instance.paint_x.w;
    let starts_from_below = instance.paint.w == GROUP_STARTS_FROM_BELOW;
    let shape_coverage = vec4<f32>(coverage_of(instance, fragment));
    let coverage = covered_or_discarded(select(shape_coverage, shape_coverage * opacity, starts_from_below));
    let layer = layer_source(instance, pixel_of(fragment));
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
    if (shape.x == SHAPE_RECT) {
        return outline_bounds(shape.y, origin);
    }
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}

fn pixel_coverage(instance: Instance, device_origin: vec2<f32>, offset: vec2<f32>) -> f32 {
    let origin = device_origin - offset;
    let placement = placement_of(instance);
    let clipped = intersect_rects(
        clipped_domain(instance.clips, instance.clip_bounds, origin),
        clipped_domain(placement.clips, placement.clip_bounds, device_origin),
    );
    let domain = intersect_rects(clipped, shape_domain(instance.shape, origin));
    if (is_empty_rect(domain)) {
        return 0.0;
    }
    let regions = Regions(instance.shape, instance.clips, placement.clips, origin, device_origin, mask_capacity(instance.shape));
    let area = covered_area(regions, domain);
    if (instance.shape.x == SHAPE_SHADOW) {
        return area * shadow_density_over_pixel(instance.shape.z, origin);
    }
    return area;
}
