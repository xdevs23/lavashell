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

fn ramp_source(
    color: vec4<f32>,
    ramp_mode: vec3<u32>,
    paint_at: vec2<f32>,
    opacity: f32,
) -> vec4<f32> {
    if (ramp_mode.x == BRUSH_SOLID) {
        return color * opacity;
    }
    let raw_t = select(
        length(paint_at),
        paint_at.x,
        ramp_mode.y == GRADIENT_LINEAR,
    );
    let extend = ramp_mode.z;
    if (extend == EXTEND_DECAL && (raw_t < 0.0 || raw_t > 1.0)) {
        return vec4<f32>(0.0);
    }
    let t = select(raw_t, ramp_extend(extend, raw_t), extend != EXTEND_DECAL);
    let uv = vec2<f32>(color.x + t * color.y, color.z);
    return textureSampleLevel(brush_image, linear_sampler, uv, 0.0) * opacity;
}

fn shade_ramp(fragment: RampFragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(ramp_coverage(fragment)));
    return Shaded(
        coverage,
        ramp_source(
            fragment.color,
            fragment.ramp_mode,
            fragment.paint_at,
            fragment.offset_opacity_clip.z,
        ),
    );
}

fn shade_glyph_ramp(fragment: GlyphRampFragment) -> Shaded {
    let coverage = masked_coverage_interpolated(
        glyph_ramp_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
        fragment.mask_uv,
        fragment.mask_bounds,
    );
    return Shaded(
        coverage,
        ramp_source(
            fragment.color,
            fragment.ramp_mode,
            fragment.paint_at,
            fragment.offset_opacity_clip.z,
        ),
    );
}

@fragment
fn fs_ramp_over(fragment: RampFragment) -> @location(0) vec4<f32> {
    let coverage = ramp_coverage(fragment);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return ramp_source(
        fragment.color,
        fragment.ramp_mode,
        fragment.paint_at,
        fragment.offset_opacity_clip.z,
    ) * coverage;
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
    let coverage = masked_coverage_over_interpolated(
        glyph_ramp_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
        fragment.mask_uv,
        fragment.mask_bounds,
    );
    if (all(coverage <= vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    return ramp_source(
        fragment.color,
        fragment.ramp_mode,
        fragment.paint_at,
        fragment.offset_opacity_clip.z,
    ) * coverage;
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
