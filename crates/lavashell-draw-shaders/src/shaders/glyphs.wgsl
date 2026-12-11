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

fn mask_affine_bilinear(record: u32, position: vec2<f32>) -> f32 {
    let tile = frame_word(record);
    let map_x = frame_floats_at(record + 1u);
    let map_y = frame_floats_at(record + 2u);
    let point = vec3<f32>(position, 1.0);
    let sample = vec2<f32>(dot(map_x.xyz, point), dot(map_y.xyz, point));
    let max_coord = vec2<f32>(tile.zw) - vec2<f32>(1.0);
    if (any(sample < vec2<f32>(0.0)) || any(sample > max_coord)) {
        return 0.0;
    }
    let uv = (vec2<f32>(tile.xy) + sample + vec2<f32>(0.5)) / vec2<f32>(textureDimensions(mask_image));
    return textureSampleLevel(mask_image, linear_sampler, uv, 0.0).r;
}

fn mask_coverage(shape: vec4<u32>, position: vec2<f32>) -> vec4<f32> {
    if (shape.w == MASK_BILINEAR) {
        return vec4<f32>(mask_bilinear(shape.y, position));
    }
    if (shape.w == MASK_AFFINE_BILINEAR) {
        return vec4<f32>(mask_affine_bilinear(shape.y, position));
    }
    let pixel = vec2<i32>(floor(position));
    let texel = textureLoad(mask_image, pixel + bitcast<vec2<i32>>(shape.yz), 0);
    if (shape.w == MASK_SINGLE_CHANNEL) {
        return vec4<f32>(texel.r);
    }
    return texel;
}

fn masked_coverage(coverage: f32, shape: vec4<u32>, local: vec2<f32>) -> vec4<f32> {
    let covered = covered_or_discarded(vec4<f32>(coverage));
    return covered_or_discarded(covered * mask_coverage(shape, local));
}

fn masked_coverage_over(coverage: f32, shape: vec4<u32>, local: vec2<f32>) -> vec4<f32> {
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(coverage) * mask_coverage(shape, local);
}

fn shade_glyph(fragment: ShapeFragment) -> Shaded {
    let coverage = masked_coverage(
        shape_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
    );
    return Shaded(coverage, shape_source(fragment));
}

@fragment
fn fs_glyph_over(fragment: ShapeFragment) -> @location(0) vec4<f32> {
    let coverage = masked_coverage_over(
        shape_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
    );
    if (all(coverage <= vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    return shape_source(fragment) * coverage;
}

@fragment
fn fs_glyph_single(fragment: ShapeFragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_dual(fragment: ShapeFragment) -> DualOutput {
    let shaded = shade_glyph(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_glyph_read(fragment: ShapeFragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}
