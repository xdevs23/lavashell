// SPDX-License-Identifier: GPL-3.0-only
@group(1) @binding(4) var external_image: texture_2d<f32>;
@group(1) @binding(5) var external_sampler: sampler;

fn external_decoded(sampled: vec4<f32>, codes: vec4<u32>) -> vec4<f32> {
    var alpha = clamp(sampled.a, 0.0, 1.0);
    var encoded = unpremultiplied(sampled);
    if (codes.z == EXTERNAL_ALPHA_UNDEFINED) {
        alpha = 1.0;
        encoded = sampled.rgb;
    }
    var linear = encoded;
    if (codes.y == SAMPLED_TRANSFER_SRGB) {
        linear = vec3<f32>(srgb_to_linear(encoded.r), srgb_to_linear(encoded.g), srgb_to_linear(encoded.b));
    }
    return vec4<f32>(srgb_primaries_to_rec2020(linear) * alpha, alpha);
}

fn external_texel(position: vec2<f32>, extent: vec2<f32>, codes: vec4<u32>) -> vec4<f32> {
    return external_decoded(textureSampleLevel(external_image, external_sampler, position / extent, 0.0), codes);
}

fn external_between_decoded_texels(position: vec2<f32>, crop: vec4<f32>, extent: vec2<f32>, codes: vec4<u32>) -> vec4<f32> {
    let low = floor(position - vec2<f32>(0.5)) + vec2<f32>(0.5);
    let high = min(low + vec2<f32>(1.0), crop.zw - vec2<f32>(0.5));
    let fraction = position - low;
    let top = mix(external_texel(low, extent, codes), external_texel(vec2<f32>(high.x, low.y), extent, codes), fraction.x);
    let bottom = mix(external_texel(vec2<f32>(low.x, high.y), extent, codes), external_texel(high, extent, codes), fraction.x);
    return mix(top, bottom, fraction.y);
}

fn external_source(instance: Instance, center: vec2<f32>) -> vec4<f32> {
    let point = vec3<f32>(center, 1.0);
    let at = vec2<f32>(dot(instance.paint_x.xyz, point), dot(instance.paint_y.xyz, point));
    let header = instance.paint.y;
    let codes = paint_words[header];
    let crop = vec4<f32>(paint_words[header + 1u]);
    let image = paint_words[header + 2u];
    let extent = vec2<f32>(image.xy);
    let inset = vec2<f32>(bitcast<f32>(codes.w));
    let position = clamp(at, crop.xy + inset, crop.zw - inset);
    if (codes.x == SAMPLING_NEAREST) {
        let centre = clamp(floor(at), crop.xy, crop.zw - vec2<f32>(1.0)) + vec2<f32>(0.5);
        return external_texel(centre, extent, codes) * instance.paint_x.w;
    }
    if (image.z == EXTERNAL_FILTERING_BETWEEN_DECODED_TEXELS) {
        return external_between_decoded_texels(position, crop, extent, codes) * instance.paint_x.w;
    }
    return external_texel(position, extent, codes) * instance.paint_x.w;
}

fn shade_external_image(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    return Shaded(vec4<f32>(coverage_of(instance, fragment)), external_source(instance, local_position(fragment)));
}

fn shade_external_glyph_image(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    let coverage = coverage_of(instance, fragment) * mask_coverage(instance, local_pixel(fragment));
    return Shaded(coverage, external_source(instance, local_position(fragment)));
}

@fragment
fn fs_external_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_external_image(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_external_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_external_image(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_external_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_external_image(fragment));
    return read_output(shaded, pixel_of(fragment));
}

@fragment
fn fs_external_glyph_image_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_external_glyph_image(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_external_glyph_image_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_external_glyph_image(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_external_glyph_image_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_external_glyph_image(fragment));
    return read_output(shaded, pixel_of(fragment));
}
