// SPDX-License-Identifier: GPL-3.0-only

fn ramp_extend(extend: u32, raw_t: f32) -> f32 {
    if (extend == EXTEND_REPEAT) {
        return clamp(raw_t - floor(raw_t), 0.0, 1.0);
    }
    let folded = raw_t - 2.0 * floor(raw_t * 0.5);
    return clamp(select(2.0 - folded, folded, folded <= 1.0), 0.0, 1.0);
}

fn ramp_source(
    color: vec4<f32>,
    ramp_mode: vec2<u32>,
    paint_at: vec2<f32>,
) -> vec4<f32> {
    var raw_t: f32;
    if (ramp_mode.x == GRADIENT_LINEAR) {
        raw_t = paint_at.x;
    } else {
        raw_t = length(paint_at);
    }
    let extend = ramp_mode.y;
    var t: f32;
    if (extend == EXTEND_CLAMP) {
        t = clamp(raw_t, 0.0, 1.0);
    } else if (extend == EXTEND_DECAL) {
        if (raw_t < 0.0 || raw_t > 1.0) {
            return vec4<f32>(0.0);
        }
        t = raw_t;
    } else {
        t = ramp_extend(extend, raw_t);
    }
    let uv = vec2<f32>(color.x + t * color.y, color.z);
    return textureSampleLevel(brush_image, linear_sampler, uv, 0.0) * color.w;
}

fn shade_ramp(fragment: RampFragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(ramp_coverage(fragment)));
    return Shaded(
        coverage,
        ramp_source(fragment.color, fragment.ramp_mode, fragment.paint_at),
    );
}

fn shade_glyph_ramp(fragment: GlyphRampFragment) -> Shaded {
    let covered = covered_or_discarded(vec4<f32>(glyph_ramp_coverage(fragment)));
    let coverage = covered_or_discarded(covered * glyph_ramp_mask_coverage(fragment));
    return Shaded(
        coverage,
        ramp_source(fragment.color, fragment.ramp_mode, fragment.paint_at),
    );
}

@fragment
fn fs_ramp_over(fragment: RampFragment) -> @location(0) vec4<f32> {
    let coverage = ramp_coverage(fragment);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return ramp_source(fragment.color, fragment.ramp_mode, fragment.paint_at) * coverage;
}

@fragment
fn fs_ramp_single(fragment: RampFragment) -> @location(0) vec4<f32> {
    let shaded = shade_ramp(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_ramp_dual(fragment: RampFragment) -> DualOutput {
    let shaded = shade_ramp(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_ramp_read(fragment: RampFragment) -> @location(0) vec4<f32> {
    let shaded = shade_ramp(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}

@fragment
fn fs_glyph_ramp_over(fragment: GlyphRampFragment) -> @location(0) vec4<f32> {
    let shape_cov = glyph_ramp_coverage(fragment);
    if (shape_cov <= 0.0) {
        return vec4<f32>(0.0);
    }
    let coverage = vec4<f32>(shape_cov) * glyph_ramp_mask_coverage(fragment);
    if (all(coverage <= vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    return ramp_source(fragment.color, fragment.ramp_mode, fragment.paint_at) * coverage;
}

@fragment
fn fs_glyph_ramp_single(fragment: GlyphRampFragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph_ramp(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_ramp_dual(fragment: GlyphRampFragment) -> DualOutput {
    let shaded = shade_glyph_ramp(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_glyph_ramp_read(fragment: GlyphRampFragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph_ramp(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}
