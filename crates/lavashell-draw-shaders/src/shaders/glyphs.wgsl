// SPDX-License-Identifier: GPL-3.0-only
@group(1) @binding(2) var mask_image: texture_2d<f32>;

fn mask_coverage(index: u32, pixel: vec2<i32>) -> vec4<f32> {
    let shape = instance_shape(index);
    let texel = textureLoad(mask_image, pixel + bitcast<vec2<i32>>(shape.yz), 0);
    if (shape.w == MASK_R8) {
        return vec4<f32>(texel.r);
    }
    return texel;
}

fn masked_coverage(fragment: Fragment) -> vec4<f32> {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment.index, fragment)));
    return covered_or_discarded(coverage * mask_coverage(fragment.index, local_pixel(fragment)));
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
