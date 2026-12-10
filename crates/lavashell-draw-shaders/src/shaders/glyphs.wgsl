// SPDX-License-Identifier: GPL-3.0-only

fn mask_texel_r(origin: vec2<i32>, max_texel: vec2<i32>, at: vec2<i32>) -> f32 {
    return textureLoad(mask_image, origin + clamp(at, vec2<i32>(0), max_texel), 0).r;
}

fn mask_bilinear(record: u32, position: vec2<f32>) -> f32 {
    let tile = frame_word(record);
    let mapping = frame_floats_at(record + 1u);
    let sample = (position - mapping.xy) * mapping.zw;
    let below = floor(sample);
    let across = sample - below;
    let at = vec2<i32>(below);
    let origin = vec2<i32>(tile.xy);
    let max_texel = vec2<i32>(tile.zw) - vec2<i32>(1);
    let upper_left = mask_texel_r(origin, max_texel, at);
    let upper_right = mask_texel_r(origin, max_texel, at + vec2<i32>(1, 0));
    let lower_left = mask_texel_r(origin, max_texel, at + vec2<i32>(0, 1));
    let lower_right = mask_texel_r(origin, max_texel, at + vec2<i32>(1, 1));
    let upper = upper_left + (upper_right - upper_left) * across.x;
    let lower = lower_left + (lower_right - lower_left) * across.x;
    return upper + (lower - upper) * across.y;
}

fn mask_coverage(shape: vec4<u32>, position: vec2<f32>) -> vec4<f32> {
    if (shape.w == MASK_BILINEAR) {
        return vec4<f32>(mask_bilinear(shape.y, position));
    }
    let pixel = vec2<i32>(floor(position));
    let texel = textureLoad(mask_image, pixel + bitcast<vec2<i32>>(shape.yz), 0);
    if (shape.w == MASK_SINGLE_CHANNEL) {
        return vec4<f32>(texel.r);
    }
    return texel;
}

fn masked_coverage(fragment: Fragment) -> vec4<f32> {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment)));
    return covered_or_discarded(coverage * mask_coverage(fragment.shape, local_position(fragment)));
}

fn shade_glyph(fragment: Fragment) -> Shaded {
    let coverage = masked_coverage(fragment);
    return Shaded(coverage, shape_source(fragment.index, local_position(fragment)));
}

@fragment
fn fs_glyph_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_glyph(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_glyph_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph(fragment);
    return read_output(shaded, pixel_of(fragment));
}
