// SPDX-License-Identifier: GPL-3.0-only
@group(1) @binding(2) var mask_image: texture_2d<f32>;

fn mask_coverage(instance: Instance, pixel: vec2<i32>) -> vec4<f32> {
    let texel = textureLoad(mask_image, pixel + bitcast<vec2<i32>>(instance.shape.yz), 0);
    if (instance.shape.w == MASK_R8) {
        return vec4<f32>(texel.r);
    }
    return texel;
}

fn shade_glyph(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    let coverage = coverage_of(instance, fragment) * mask_coverage(instance, local_pixel(fragment));
    return Shaded(coverage, shape_source(instance, local_position(fragment)));
}

@fragment
fn fs_glyph_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_glyph(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_glyph(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_glyph_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_glyph(fragment));
    return read_output(shaded, pixel_of(fragment));
}
