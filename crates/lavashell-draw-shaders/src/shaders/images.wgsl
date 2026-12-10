// SPDX-License-Identifier: GPL-3.0-only

fn image_texel(place: vec4<u32>, readable: vec4<u32>, texel: vec2<f32>) -> vec4<f32> {
    let low = vec2<i32>(readable.xy);
    let high = vec2<i32>(readable.zw) - vec2<i32>(1);
    return textureLoad(brush_image, vec2<i32>(place.xy) + clamp(vec2<i32>(texel), low, high), 0);
}

fn image_level(header: u32, level: u32) -> vec4<u32> {
    return frame_word(header + 2u + level);
}

fn readable_in_level(header: u32, level: u32) -> vec4<u32> {
    if (level == 0u) {
        return frame_word(header + 1u);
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
    let codes = frame_word(header);
    let detail = bitcast<f32>(codes.z);
    let coarsest = codes.y - 1u;
    let finer = u32(clamp(floor(detail), 0.0, f32(coarsest)));
    let between = clamp(detail - f32(finer), 0.0, 1.0);
    let fine = image_bilinear(header, finer, at);
    let coarse = image_bilinear(header, min(finer + 1u, coarsest), at);
    return fine + (coarse - fine) * between;
}

fn ramp_extend(extend: u32, raw_t: f32) -> f32 {
    switch extend {
        case EXTEND_CLAMP: {
            return clamp(raw_t, 0.0, 1.0);
        }
        case EXTEND_REPEAT: {
            return clamp(raw_t - floor(raw_t), 0.0, 1.0);
        }
        default: {
            let folded = raw_t - 2.0 * floor(raw_t * 0.5);
            return clamp(select(2.0 - folded, folded, folded <= 1.0), 0.0, 1.0);
        }
    }
}

fn ramp_source(fragment: Fragment) -> vec4<f32> {
    let raw_t = select(
        length(fragment.paint_at),
        fragment.paint_at.x,
        fragment.paint.y == GRADIENT_LINEAR,
    );
    let extend = fragment.paint.z;
    if (extend == EXTEND_DECAL && (raw_t < 0.0 || raw_t > 1.0)) {
        return vec4<f32>(0.0);
    }
    let t = select(raw_t, ramp_extend(extend, raw_t), extend != EXTEND_DECAL);
    let uv = vec2<f32>(fragment.color.x + t * fragment.color.y, fragment.color.z);
    return textureSampleLevel(brush_image, linear_sampler, uv, 0.0) * fragment.offset_opacity.z;
}

fn image_source(fragment: Fragment) -> vec4<f32> {
    if (fragment.paint.x == BRUSH_RAMP) {
        return ramp_source(fragment);
    }
    let at = paint_position(fragment.index, local_position(fragment));
    let header = fragment.paint.y;
    var sampled = vec4<f32>(0.0);
    switch frame_word(header).x {
        case SAMPLING_NEAREST: {
            sampled = image_texel(image_level(header, 0u), frame_word(header + 1u), floor(at));
        }
        case SAMPLING_LINEAR: {
            sampled = image_bilinear(header, 0u, at);
        }
        default: {
            sampled = image_mipmapped(header, at);
        }
    }
    return sampled * fragment.offset_opacity.z;
}

fn shade_image(fragment: Fragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment)));
    return Shaded(coverage, image_source(fragment));
}

fn shade_glyph_image(fragment: Fragment) -> Shaded {
    let coverage = masked_coverage(fragment);
    return Shaded(coverage, image_source(fragment));
}

@fragment
fn fs_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_image(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_image(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_image(fragment);
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_glyph_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph_image(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_glyph_image(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_glyph_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph_image(fragment);
    return read_output(shaded, pixel_of(fragment));
}
