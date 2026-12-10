// SPDX-License-Identifier: GPL-3.0-only

fn mask_bilinear(record: u32, position: vec2<f32>) -> f32 {
    let tile = frame_word(record);
    let mapping = frame_floats_at(record + 1u);
    let sample = clamp(
        (position - mapping.xy) * mapping.zw,
        vec2<f32>(0.0),
        vec2<f32>(tile.zw) - vec2<f32>(1.0),
    );
    let uv = (vec2<f32>(tile.xy) + sample + vec2<f32>(0.5)) / vec2<f32>(textureDimensions(mask_image));
    return textureSampleLevel(mask_image, linear_sampler, uv, 0.0).r;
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
    return Shaded(coverage, shape_source(fragment));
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
