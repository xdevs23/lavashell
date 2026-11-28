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
@group(1) @binding(0) var layer_image: texture_2d<f32>;
@group(1) @binding(1) var destination_image: texture_2d<f32>;

var<push_constant> constants: DrawConstants;

fn outline_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(outline_words[index]);
}

fn paint_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(paint_words[index]);
}

struct Fragment {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) index: u32,
};

struct Shaded {
    coverage: f32,
    source: vec4<f32>,
};

struct DualOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) kept: vec4<f32>,
};

@vertex
fn vs_instance(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Fragment {
    let quad = instances[index].quad;
    let right = corner == 1u || corner == 3u || corner == 4u;
    let bottom = corner == 2u || corner == 4u || corner == 5u;
    let at = vec2<f32>(select(quad.x, quad.z, right), select(quad.y, quad.w, bottom));
    var out: Fragment;
    out.position = vec4<f32>(at / constants.viewport * 2.0 - vec2<f32>(1.0), 0.0, 1.0);
    out.index = index;
    return out;
}

fn pixel_of(fragment: Fragment) -> vec2<i32> {
    return vec2<i32>(floor(fragment.position.xy));
}

fn coverage_of(instance: Instance, fragment: Fragment) -> f32 {
    return clamp(pixel_coverage(instance, floor(fragment.position.xy)), 0.0, 1.0);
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

fn layer_source(instance: Instance, pixel: vec2<i32>) -> vec4<f32> {
    let at = pixel - constants.layer_offset;
    var layer = vec4<f32>(0.0);
    if (all(at >= constants.layer_valid_min) && all(at < constants.layer_valid_max)) {
        layer = textureLoad(layer_image, at, 0);
    }
    if (instance.paint.z == LAYER_TINTED) {
        return blend_full(BLEND_SRC_OVER, instance.color, layer);
    }
    return layer * instance.paint_x.w;
}

fn shade_shape(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    return Shaded(coverage_of(instance, fragment), shape_source(instance, fragment.position.xy));
}

fn shade_layer(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    return Shaded(coverage_of(instance, fragment), layer_source(instance, pixel_of(fragment)));
}

fn dual_output(shaded: Shaded) -> DualOutput {
    var kept = vec4<f32>(0.0);
    switch constants.blend {
        case BLEND_DST_IN, BLEND_DST_ATOP: {
            kept = vec4<f32>(clamp(shaded.source.a, 0.0, 1.0));
        }
        case BLEND_MODULATE: {
            kept = vec4<f32>(shaded.source.rgb, clamp(shaded.source.a, 0.0, 1.0));
        }
        default: {}
    }
    let coverage = shaded.coverage;
    return DualOutput(shaded.source * coverage, vec4<f32>(1.0 - coverage) + kept * coverage);
}

fn read_output(shaded: Shaded, pixel: vec2<i32>) -> vec4<f32> {
    let destination = textureLoad(destination_image, pixel, 0);
    let blended = blend_full(constants.blend, shaded.source, destination);
    if (shaded.coverage >= 1.0) {
        return blended;
    }
    return destination + (blended - destination) * shaded.coverage;
}

@fragment
fn fs_shape_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_shape(fragment);
    if (shaded.coverage <= 0.0) {
        discard;
    }
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_shape_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_shape(fragment);
    if (shaded.coverage <= 0.0) {
        discard;
    }
    return dual_output(shaded);
}

@fragment
fn fs_shape_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_shape(fragment);
    if (shaded.coverage <= 0.0) {
        discard;
    }
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_layer_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_layer(fragment);
    if (shaded.coverage <= 0.0) {
        discard;
    }
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_layer_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_layer(fragment);
    if (shaded.coverage <= 0.0) {
        discard;
    }
    return dual_output(shaded);
}

@fragment
fn fs_layer_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_layer(fragment);
    if (shaded.coverage <= 0.0) {
        discard;
    }
    return read_output(shaded, pixel_of(fragment));
}

fn pixel_coverage(instance: Instance, origin: vec2<f32>) -> f32 {
    var domain = vec4<f32>(0.0, 0.0, 1.0, 1.0);
    if (instance.clips.z != 0u) {
        domain = intersect_rects(domain, instance.clip_bounds - vec4<f32>(origin, origin));
        if (is_empty_rect(domain)) {
            return 0.0;
        }
    }
    let clips_only = Regions(NO_OUTLINE, NO_OUTLINE, instance.clips.x, instance.clips.y);
    let shape = instance.shape;
    switch shape.x {
        case SHAPE_ROUNDED_RECT: {
            return convex_area(domain, origin, Regions(shape.y, NO_OUTLINE, instance.clips.x, instance.clips.y));
        }
        case SHAPE_BAND: {
            let outer = convex_area(domain, origin, Regions(shape.y, NO_OUTLINE, instance.clips.x, instance.clips.y));
            let both = convex_area(domain, origin, Regions(shape.y, shape.z, instance.clips.x, instance.clips.y));
            return max(outer - both, 0.0);
        }
        case SHAPE_PATH: {
            return path_area(domain, origin, shape.y, shape.z, clips_only);
        }
        case SHAPE_SHADOW: {
            let open = convex_area(domain, origin, clips_only);
            var shaded = open;
            if (shape.w == SHADOW_CUT) {
                let caster = Regions(shape.y, NO_OUTLINE, instance.clips.x, instance.clips.y);
                shaded = max(open - convex_area(domain, origin, caster), 0.0);
            }
            return shadow_density_over_pixel(shape.z, origin) * shaded;
        }
        default: {
            return convex_area(domain, origin, clips_only);
        }
    }
}
