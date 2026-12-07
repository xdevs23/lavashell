// SPDX-License-Identifier: GPL-3.0-only
@group(1) @binding(4) var external_image: texture_2d<f32>;
@group(1) @binding(5) var external_sampler: sampler;

struct ExternalDecoding {
    transfer: u32,
    alpha: u32,
    working_from_source: array<vec3<f32>, 3>,
};

fn external_scene_linear(encoded: f32, transfer: u32) -> f32 {
    switch transfer {
        case SAMPLED_TRANSFER_SRGB: {
            return srgb_to_linear(encoded);
        }
        case SAMPLED_TRANSFER_PQ: {
            return pq_to_linear(encoded);
        }
        case SAMPLED_TRANSFER_HLG: {
            return hlg_to_scene_linear(encoded);
        }
        default: {
            return encoded;
        }
    }
}

fn external_decoded(sampled: vec4<f32>, decoding: ExternalDecoding) -> vec4<f32> {
    var alpha = clamp(sampled.a, 0.0, 1.0);
    var encoded = sampled.rgb;
    if (decoding.alpha == EXTERNAL_ALPHA_PREMULTIPLIED) {
        encoded = unpremultiplied(sampled);
    }
    if (decoding.alpha == EXTERNAL_ALPHA_UNDEFINED) {
        alpha = 1.0;
    }
    let scene = vec3<f32>(
        external_scene_linear(encoded.r, decoding.transfer),
        external_scene_linear(encoded.g, decoding.transfer),
        external_scene_linear(encoded.b, decoding.transfer),
    );
    var working = rows_times(decoding.working_from_source, scene);
    if (decoding.transfer == SAMPLED_TRANSFER_HLG) {
        working = hlg_displayed(working);
    }
    return vec4<f32>(working * alpha, alpha);
}

fn external_texel(position: vec2<f32>, extent: vec2<f32>, decoding: ExternalDecoding) -> vec4<f32> {
    return external_decoded(textureSampleLevel(external_image, external_sampler, position / extent, 0.0), decoding);
}

fn external_between_decoded_texels(position: vec2<f32>, crop: vec4<f32>, extent: vec2<f32>, decoding: ExternalDecoding) -> vec4<f32> {
    let low = floor(position - vec2<f32>(0.5)) + vec2<f32>(0.5);
    let high = min(low + vec2<f32>(1.0), crop.zw - vec2<f32>(0.5));
    let fraction = position - low;
    let top = mix(external_texel(low, extent, decoding), external_texel(vec2<f32>(high.x, low.y), extent, decoding), fraction.x);
    let bottom = mix(external_texel(vec2<f32>(low.x, high.y), extent, decoding), external_texel(high, extent, decoding), fraction.x);
    return mix(top, bottom, fraction.y);
}

fn external_source(index: u32, center: vec2<f32>) -> vec4<f32> {
    let at = paint_position(index, center);
    let header = instance_paint(index).y;
    let codes = frame_words[header];
    let crop = vec4<f32>(frame_words[header + 1u]);
    let image = frame_words[header + 2u];
    let decoding = ExternalDecoding(
        codes.y,
        codes.z,
        array<vec3<f32>, 3>(
            bitcast<vec3<f32>>(frame_words[header + 3u].xyz),
            bitcast<vec3<f32>>(frame_words[header + 4u].xyz),
            bitcast<vec3<f32>>(frame_words[header + 5u].xyz),
        ),
    );
    let extent = vec2<f32>(image.xy);
    let inset = vec2<f32>(bitcast<f32>(codes.w));
    let position = clamp(at, crop.xy + inset, crop.zw - inset);
    if (codes.x == SAMPLING_NEAREST) {
        let centre = clamp(floor(at), crop.xy, crop.zw - vec2<f32>(1.0)) + vec2<f32>(0.5);
        return external_texel(centre, extent, decoding) * paint_opacity(index);
    }
    if (image.z == EXTERNAL_FILTERING_BETWEEN_DECODED_TEXELS) {
        return external_between_decoded_texels(position, crop, extent, decoding) * paint_opacity(index);
    }
    return external_texel(position, extent, decoding) * paint_opacity(index);
}

fn shade_external_image(fragment: Fragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment.index, fragment)));
    return Shaded(coverage, external_source(fragment.index, local_position(fragment)));
}

fn shade_external_glyph_image(fragment: Fragment) -> Shaded {
    let coverage = masked_coverage(fragment);
    return Shaded(coverage, external_source(fragment.index, local_position(fragment)));
}

@fragment
fn fs_external_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_image(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_external_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_external_image(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_external_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_image(fragment);
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_external_glyph_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_glyph_image(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_external_glyph_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_external_glyph_image(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_external_glyph_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_glyph_image(fragment);
    return read_output(shaded, pixel_of(fragment));
}
