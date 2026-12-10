// SPDX-License-Identifier: GPL-3.0-only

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

fn shade_ramp(fragment: Fragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment)));
    return Shaded(coverage, ramp_source(fragment));
}

fn shade_glyph_ramp(fragment: Fragment) -> Shaded {
    let coverage = masked_coverage(fragment);
    return Shaded(coverage, ramp_source(fragment));
}

@fragment
fn fs_ramp_over(fragment: Fragment) -> @location(0) vec4<f32> {
    let coverage = coverage_of(fragment);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return ramp_source(fragment) * coverage;
}

@fragment
fn fs_ramp_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_ramp(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_ramp_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_ramp(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_ramp_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_ramp(fragment);
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_glyph_ramp_over(fragment: Fragment) -> @location(0) vec4<f32> {
    let coverage = masked_coverage_over(fragment);
    if (all(coverage <= vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    return ramp_source(fragment) * coverage;
}

@fragment
fn fs_glyph_ramp_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph_ramp(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_ramp_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_glyph_ramp(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_glyph_ramp_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph_ramp(fragment);
    return read_output(shaded, pixel_of(fragment));
}
