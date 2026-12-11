// SPDX-License-Identifier: GPL-3.0-only

struct ExternalDecoding {
    transfer: u32,
    alpha: u32,
    working_from_source: array<vec3<f32>, 3>,
    tone_map_mode: u32,
    e_source: f32,
    max_lum: f32,
    knee: f32,
    target_peak: f32,
};

// https://www.itu.int/pub/R-REP-BT.2390
fn tone_map_bt2390(rgb: vec3<f32>, decoding: ExternalDecoding) -> vec3<f32> {
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    if (peak <= 0.0) {
        return rgb;
    }
    let e1 = linear_to_pq(peak) / decoding.e_source;
    if (e1 <= decoding.knee) {
        return rgb;
    }
    var mapped = decoding.target_peak;
    if (e1 < 1.0) {
        let t = (e1 - decoding.knee) / (1.0 - decoding.knee);
        let t2 = t * t;
        let t3 = t2 * t;
        let e2 = (2.0 * t3 - 3.0 * t2 + 1.0) * decoding.knee
            + (t3 - 2.0 * t2 + t) * (1.0 - decoding.knee)
            + (-2.0 * t3 + 3.0 * t2) * decoding.max_lum;
        mapped = pq_to_linear(e2 * decoding.e_source);
    }
    return rgb * (mapped / peak);
}

fn tone_map_extended_linear(rgb: vec3<f32>, target_peak: f32) -> vec3<f32> {
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    if (peak > target_peak) {
        return rgb * (target_peak / peak);
    }
    return rgb;
}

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
    switch decoding.tone_map_mode {
        case TONE_MAP_BT2390: {
            working = tone_map_bt2390(working, decoding);
        }
        case TONE_MAP_EXTENDED_LINEAR: {
            working = tone_map_extended_linear(working, decoding.target_peak);
        }
        default: {}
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

fn external_source(fragment: IndexedFragment) -> vec4<f32> {
    let at = paint_position(
        fragment.paint_index.y,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
    );
    let header = fragment.paint_index.x;
    let opacity = fragment.offset_opacity_clip.z;
    let codes = frame_word(header);
    let crop = vec4<f32>(frame_word(header + 1u));
    let image = frame_word(header + 2u);
    let tone_map = frame_word(header + 6u);
    let tone_map_params = bitcast<vec4<f32>>(frame_word(header + 7u));
    let decoding = ExternalDecoding(
        codes.y,
        codes.z,
        array<vec3<f32>, 3>(
            bitcast<vec3<f32>>(frame_word(header + 3u).xyz),
            bitcast<vec3<f32>>(frame_word(header + 4u).xyz),
            bitcast<vec3<f32>>(frame_word(header + 5u).xyz),
        ),
        tone_map.x,
        tone_map_params.x,
        tone_map_params.y,
        tone_map_params.z,
        tone_map_params.w,
    );
    let extent = vec2<f32>(image.xy);
    let inset = vec2<f32>(bitcast<f32>(codes.w));
    let position = clamp(at, crop.xy + inset, crop.zw - inset);
    if (codes.x == SAMPLING_NEAREST) {
        let centre = clamp(floor(at), crop.xy, crop.zw - vec2<f32>(1.0)) + vec2<f32>(0.5);
        return external_texel(centre, extent, decoding) * opacity;
    }
    if (image.z == EXTERNAL_FILTERING_BETWEEN_DECODED_TEXELS) {
        return external_between_decoded_texels(position, crop, extent, decoding) * opacity;
    }
    return external_texel(position, extent, decoding) * opacity;
}

fn shade_external_image(fragment: IndexedFragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(indexed_coverage(fragment)));
    return Shaded(coverage, external_source(fragment));
}

fn shade_external_glyph_image(fragment: IndexedFragment) -> Shaded {
    let coverage = masked_coverage(
        indexed_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
    );
    return Shaded(coverage, external_source(fragment));
}

@fragment
fn fs_external_image_single(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_image(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_external_image_dual(fragment: IndexedFragment) -> DualOutput {
    let shaded = shade_external_image(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_external_image_read(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_image(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}

@fragment
fn fs_external_glyph_image_single(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_glyph_image(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_external_glyph_image_dual(fragment: IndexedFragment) -> DualOutput {
    let shaded = shade_external_glyph_image(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_external_glyph_image_read(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_external_glyph_image(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}
