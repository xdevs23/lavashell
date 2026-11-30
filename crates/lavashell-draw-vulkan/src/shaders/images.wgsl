// SPDX-License-Identifier: GPL-3.0-only
@group(1) @binding(3) var brush_image: texture_2d<f32>;

fn image_texel(place: vec4<u32>, readable: vec4<u32>, texel: vec2<f32>) -> vec4<f32> {
    let low = vec2<f32>(readable.xy);
    let high = vec2<f32>(readable.zw - vec2<u32>(1u));
    return textureLoad(brush_image, vec2<i32>(place.xy + vec2<u32>(clamp(texel, low, high))), 0);
}

fn image_level(header: u32, level: u32) -> vec4<u32> {
    return paint_words[header + 2u + level];
}

fn readable_in_level(header: u32, level: u32) -> vec4<u32> {
    if (level == 0u) {
        return paint_words[header + 1u];
    }
    return vec4<u32>(vec2<u32>(0u), image_level(header, level).zw);
}

fn image_bilinear(header: u32, level: u32, at: vec2<f32>) -> vec4<f32> {
    let base = image_level(header, 0u);
    let place = image_level(header, level);
    let readable = readable_in_level(header, level);
    let position = at * vec2<f32>(place.zw) / vec2<f32>(base.zw) - vec2<f32>(0.5);
    let below = floor(position);
    let across = position - below;
    let upper_left = image_texel(place, readable, below);
    let upper_right = image_texel(place, readable, below + vec2<f32>(1.0, 0.0));
    let lower_left = image_texel(place, readable, below + vec2<f32>(0.0, 1.0));
    let lower_right = image_texel(place, readable, below + vec2<f32>(1.0));
    let upper = upper_left + (upper_right - upper_left) * across.x;
    let lower = lower_left + (lower_right - lower_left) * across.x;
    return upper + (lower - upper) * across.y;
}

fn image_mipmapped(header: u32, at: vec2<f32>) -> vec4<f32> {
    let codes = paint_words[header];
    let detail = bitcast<f32>(codes.z);
    let coarsest = codes.y - 1u;
    let finer = u32(clamp(floor(detail), 0.0, f32(coarsest)));
    let between = clamp(detail - f32(finer), 0.0, 1.0);
    let fine = image_bilinear(header, finer, at);
    let coarse = image_bilinear(header, min(finer + 1u, coarsest), at);
    return fine + (coarse - fine) * between;
}

fn image_source(instance: Instance, center: vec2<f32>) -> vec4<f32> {
    let point = vec3<f32>(center, 1.0);
    let at = vec2<f32>(dot(instance.paint_x.xyz, point), dot(instance.paint_y.xyz, point));
    let header = instance.paint.y;
    var sampled = vec4<f32>(0.0);
    switch paint_words[header].x {
        case SAMPLING_NEAREST: {
            sampled = image_texel(image_level(header, 0u), paint_words[header + 1u], floor(at));
        }
        case SAMPLING_LINEAR: {
            sampled = image_bilinear(header, 0u, at);
        }
        default: {
            sampled = image_mipmapped(header, at);
        }
    }
    return sampled * instance.paint_x.w;
}

fn shade_image(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    return Shaded(vec4<f32>(coverage_of(instance, fragment)), image_source(instance, local_position(fragment)));
}

fn shade_glyph_image(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    let coverage = coverage_of(instance, fragment) * mask_coverage(instance, local_pixel(fragment));
    return Shaded(coverage, image_source(instance, local_position(fragment)));
}

@fragment
fn fs_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_image(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_image(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_image(fragment));
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_glyph_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_glyph_image(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_glyph_image(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_glyph_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_glyph_image(fragment));
    return read_output(shaded, pixel_of(fragment));
}
