// SPDX-License-Identifier: GPL-3.0-only

struct BlurConstants {
    source_offset: vec2<i32>,
    source_size: vec2<i32>,
    valid_min: vec2<i32>,
    valid_max: vec2<i32>,
    destination_offset: vec2<i32>,
    edge: u32,
    first_weight: u32,
    radius: u32,
    size_alignment: u32,
    tail_alignment: vec2<u32>,
};

var<push_constant> blur: BlurConstants;

// https://www.w3.org/TR/WGSL/#pack2x16float-builtin
const F16_MAX: f32 = 65504.0;

fn frame_floats_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(frame_word(index));
}

fn round_f16(color: vec4<f32>) -> vec4<f32> {
    let clamped = clamp(color, vec4<f32>(-F16_MAX), vec4<f32>(F16_MAX));
    let safe = select(vec4<f32>(0.0), clamped, color == color);
    let rounded = vec4<f32>(
        unpack2x16float(pack2x16float(safe.xy)),
        unpack2x16float(pack2x16float(safe.zw)),
    );
    let in_range = (color == color) & (abs(color) <= vec4<f32>(F16_MAX));
    return select(color, rounded, in_range);
}

fn sample_source(x: i32, y: i32) -> vec4<f32> {
    var at = vec2<i32>(x, y);
    if (blur.edge == EDGE_DECAL) {
        if (any(at < vec2<i32>(0)) || any(at >= blur.source_size)) {
            return vec4<f32>(0.0);
        }
    } else {
        at = clamp(at, vec2<i32>(0), blur.source_size - vec2<i32>(1));
    }
    let texel = at + blur.source_offset;
    if (any(texel < blur.valid_min) || any(texel >= blur.valid_max)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(source_image, texel, 0);
}

fn destination(position: vec4<f32>) -> vec2<i32> {
    return vec2<i32>(floor(position.xy)) - blur.destination_offset;
}

fn source_inv_size() -> vec2<f32> {
    return vec2<f32>(1.0) / vec2<f32>(textureDimensions(source_image));
}

fn safe_bilinear_min() -> vec2<f32> {
    return vec2<f32>(max(blur.source_offset, blur.valid_min)) + vec2<f32>(0.5);
}

fn safe_bilinear_max() -> vec2<f32> {
    return vec2<f32>(min(blur.source_offset + blur.source_size, blur.valid_max)) - vec2<f32>(0.5);
}

fn kernel_weight(distance: u32) -> f32 {
    let packed = frame_floats_at(blur.first_weight + (distance >> 2u));
    return packed[distance & 3u];
}

fn convolve(at: vec2<i32>, step: vec2<i32>) -> vec4<f32> {
    let step_f = vec2<f32>(step);
    let base = at + blur.source_offset;
    let center = vec2<f32>(base) + vec2<f32>(0.5);
    let reach = step_f * f32(blur.radius) + vec2<f32>(step.yx);
    if (all(center - reach >= safe_bilinear_min()) && all(center + reach <= safe_bilinear_max())) {
        let inv_size = source_inv_size();
        var sum = textureLoad(source_image, base, 0) * kernel_weight(0u);
        var distance = 1u;
        loop {
            if (distance + 1u > blur.radius) {
                break;
            }
            let w0 = kernel_weight(distance);
            let w1 = kernel_weight(distance + 1u);
            let w = w0 + w1;
            let delta = select(0.0, w1 / w, w > 0.0);
            let offset = step_f * (f32(distance) + delta);
            sum += (textureSampleLevel(source_image, source_sampler, (center + offset) * inv_size, 0.0)
                + textureSampleLevel(source_image, source_sampler, (center - offset) * inv_size, 0.0))
                * w;
            distance += 2u;
        }
        if (distance == blur.radius) {
            let offset = step * i32(distance);
            sum += (textureLoad(source_image, base + offset, 0)
                + textureLoad(source_image, base - offset, 0))
                * kernel_weight(distance);
        }
        return round_f16(sum);
    }
    var sum = sample_source(at.x, at.y) * kernel_weight(0u);
    for (var distance = 1u; distance <= blur.radius; distance++) {
        let offset = step * i32(distance);
        let pos = at + offset;
        let neg = at - offset;
        sum += (sample_source(pos.x, pos.y) + sample_source(neg.x, neg.y))
            * kernel_weight(distance);
    }
    return round_f16(sum);
}

@fragment
fn fs_downsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = destination(position);
    let base = vec2<f32>(2 * at + blur.source_offset);
    let lo_xy = base + vec2<f32>(0.25);
    let hi_xy = base + vec2<f32>(1.75);
    if (all(lo_xy >= safe_bilinear_min()) && all(hi_xy <= safe_bilinear_max())) {
        let inv_size = source_inv_size();
        let p0 = lo_xy * inv_size;
        let p1 = hi_xy * inv_size;
        return round_f16(0.25 * (
            textureSampleLevel(source_image, source_sampler, vec2<f32>(p0.x, p0.y), 0.0)
                + textureSampleLevel(source_image, source_sampler, vec2<f32>(p1.x, p0.y), 0.0)
                + textureSampleLevel(source_image, source_sampler, vec2<f32>(p0.x, p1.y), 0.0)
                + textureSampleLevel(source_image, source_sampler, vec2<f32>(p1.x, p1.y), 0.0)
        ));
    }
    var sum = vec4<f32>(0.0);
    for (var y_tap = 0u; y_tap < DOWNSAMPLE_TAP_COUNT; y_tap++) {
        let wy = DOWNSAMPLE_TAPS[y_tap];
        var row = vec4<f32>(0.0);
        for (var x_tap = 0u; x_tap < DOWNSAMPLE_TAP_COUNT; x_tap++) {
            let wx = DOWNSAMPLE_TAPS[x_tap];
            row += sample_source(2 * at.x + i32(wx.x), 2 * at.y + i32(wy.x)) * wx.y;
        }
        sum += row * wy.y;
    }
    return round_f16(sum);
}

@fragment
fn fs_convolve_rows(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return convolve(destination(position), vec2<i32>(1, 0));
}

@fragment
fn fs_convolve_columns(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return convolve(destination(position), vec2<i32>(0, 1));
}

fn upsample_weight_after(index: i32) -> f32 {
    let near = UPSAMPLE_NEAR_WEIGHT;
    return select(1.0 - near, near, index % 2 == 0);
}

@fragment
fn fs_upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = destination(position);
    let coord = (vec2<f32>(at) + vec2<f32>(0.5)) * 0.5 + vec2<f32>(blur.source_offset);
    if (all(coord >= safe_bilinear_min()) && all(coord <= safe_bilinear_max())) {
        let uv = coord * source_inv_size();
        return round_f16(textureSampleLevel(source_image, source_sampler, uv, 0.0));
    }
    let first = (at - vec2<i32>(1)) >> vec2<u32>(1u);
    let tx = upsample_weight_after(at.x);
    let ty = upsample_weight_after(at.y);
    return round_f16(
        sample_source(first.x, first.y) * ((1.0 - tx) * (1.0 - ty))
            + sample_source(first.x + 1, first.y) * (tx * (1.0 - ty))
            + sample_source(first.x, first.y + 1) * ((1.0 - tx) * ty)
            + sample_source(first.x + 1, first.y + 1) * (tx * ty),
    );
}
