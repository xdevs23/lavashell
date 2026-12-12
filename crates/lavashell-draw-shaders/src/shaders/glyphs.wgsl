// SPDX-License-Identifier: GPL-3.0-only

struct MaskVertex {
    uv: vec2<f32>,
    bounds: vec4<f32>,
};

fn mask_vertex(shape: vec4<u32>, local_at: vec3<f32>) -> MaskVertex {
    if (!shape_has_mask(shape)) {
        return MaskVertex(vec2<f32>(0.0), vec4<f32>(0.0));
    }
    if (shape.w == MASK_BILINEAR) {
        let tile = frame_word(shape.y);
        let mapping = frame_floats_at(shape.y + 1u);
        let inv_size = vec2<f32>(1.0) / vec2<f32>(textureDimensions(mask_image));
        let sample = (local_at.xy - mapping.xy) * mapping.zw;
        let origin = vec2<f32>(tile.xy) + vec2<f32>(0.5);
        let uv = (origin + sample) * inv_size;
        let max_uv = (origin + vec2<f32>(tile.zw) - vec2<f32>(1.0)) * inv_size;
        return MaskVertex(uv, vec4<f32>(origin * inv_size, max_uv));
    }
    if (shape.w == MASK_AFFINE_BILINEAR) {
        let tile = frame_word(shape.y);
        let map_x = frame_floats_at(shape.y + 1u);
        let map_y = frame_floats_at(shape.y + 2u);
        let inv_size = vec2<f32>(1.0) / vec2<f32>(textureDimensions(mask_image));
        let sample = vec2<f32>(dot(map_x.xyz, local_at), dot(map_y.xyz, local_at));
        let origin = vec2<f32>(tile.xy) + vec2<f32>(0.5);
        let uv = (origin + sample) * inv_size;
        let max_uv = (origin + vec2<f32>(tile.zw) - vec2<f32>(1.0)) * inv_size;
        return MaskVertex(uv, vec4<f32>(origin * inv_size, max_uv));
    }
    return MaskVertex(vec2<f32>(0.0), vec4<f32>(0.0));
}

fn mask_texel_coverage(shape: vec4<u32>, position: vec2<f32>) -> vec4<f32> {
    let pixel = vec2<i32>(floor(position));
    let texel = textureLoad(mask_image, pixel + bitcast<vec2<i32>>(shape.yz), 0);
    if (shape.w == MASK_SINGLE_CHANNEL) {
        return vec4<f32>(texel.r);
    }
    return texel;
}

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
    if (!shape_has_mask(shape)) {
        return vec4<f32>(1.0);
    }
    if (shape.w == MASK_BILINEAR) {
        return vec4<f32>(mask_bilinear(shape.y, position));
    }
    if (shape.w == MASK_AFFINE_BILINEAR) {
        return vec4<f32>(mask_affine_bilinear(shape.y, position));
    }
    return mask_texel_coverage(shape, position);
}

fn mask_coverage_interpolated(
    shape: vec4<u32>,
    position: vec2<f32>,
    mask_uv: vec2<f32>,
    mask_bounds: vec4<f32>,
) -> vec4<f32> {
    if (!shape_has_mask(shape)) {
        return vec4<f32>(1.0);
    }
    if (shape.w == MASK_BILINEAR) {
        let uv = clamp(mask_uv, mask_bounds.xy, mask_bounds.zw);
        return vec4<f32>(textureSampleLevel(mask_image, linear_sampler, uv, 0.0).r);
    }
    if (shape.w == MASK_AFFINE_BILINEAR) {
        if (any(mask_uv < mask_bounds.xy) || any(mask_uv > mask_bounds.zw)) {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(textureSampleLevel(mask_image, linear_sampler, mask_uv, 0.0).r);
    }
    return mask_texel_coverage(shape, position);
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

fn masked_coverage_interpolated(
    coverage: f32,
    shape: vec4<u32>,
    local: vec2<f32>,
    mask_uv: vec2<f32>,
    mask_bounds: vec4<f32>,
) -> vec4<f32> {
    let covered = covered_or_discarded(vec4<f32>(coverage));
    return covered_or_discarded(
        covered * mask_coverage_interpolated(shape, local, mask_uv, mask_bounds),
    );
}

fn masked_coverage_over_interpolated(
    coverage: f32,
    shape: vec4<u32>,
    local: vec2<f32>,
    mask_uv: vec2<f32>,
    mask_bounds: vec4<f32>,
) -> vec4<f32> {
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(coverage) * mask_coverage_interpolated(shape, local, mask_uv, mask_bounds);
}

fn shade_glyph(fragment: GlyphFragment) -> Shaded {
    let coverage = masked_coverage_interpolated(
        glyph_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
        fragment.mask_uv,
        fragment.mask_bounds,
    );
    return Shaded(coverage, glyph_source(fragment));
}

@fragment
fn fs_glyph_over(fragment: GlyphFragment) -> @location(0) vec4<f32> {
    let coverage = masked_coverage_over_interpolated(
        glyph_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
        fragment.mask_uv,
        fragment.mask_bounds,
    );
    if (all(coverage <= vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    return glyph_source(fragment) * coverage;
}

@fragment
fn fs_glyph_single(fragment: GlyphFragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_glyph_dual(fragment: GlyphFragment) -> DualOutput {
    let shaded = shade_glyph(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_glyph_read(fragment: GlyphFragment) -> @location(0) vec4<f32> {
    let shaded = shade_glyph(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}
