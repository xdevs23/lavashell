// SPDX-License-Identifier: GPL-3.0-only

struct EncodeConstants {
    working_to_output: array<vec3<f32>, 3>,
    code_steps: vec2<f32>,
    transfer: u32,
    channels: u32,
};

@group(0) @binding(0) var working_image: texture_2d<f32>;

var<push_constant> encode: EncodeConstants;

// https://www.w3.org/TR/css-color-4/#color-conversion-code
fn linear_to_srgb(linear: f32) -> f32 {
    if (linear <= 0.0031308) {
        return linear * 12.92;
    }
    return 1.055 * pow(linear, 1.0 / 2.4) - 0.055;
}

// https://www.itu.int/rec/R-REC-BT.2100
fn linear_to_pq(linear: f32) -> f32 {
    let luminance = clamp(linear / PQ_PEAK_IN_WORKING_UNITS, 0.0, 1.0);
    let powered = pow(luminance, PQ_M1);
    return pow((PQ_C1 + PQ_C2 * powered) / (1.0 + PQ_C3 * powered), PQ_M2);
}

fn transferred(linear: f32) -> f32 {
    switch encode.transfer {
        case TRANSFER_SRGB: {
            return linear_to_srgb(linear);
        }
        case TRANSFER_PQ: {
            return linear_to_pq(linear);
        }
        case TRANSFER_SC_RGB: {
            return linear * SCRGB_WORKING_SCALE;
        }
        default: {
            return linear;
        }
    }
}

fn nearest_code(encoded: f32, steps: f32) -> f32 {
    return floor(clamp(encoded, 0.0, 1.0) * steps + 0.5) / steps;
}

@fragment
fn fs_encode(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<u32>(floor(position.xy));
    let working = textureLoad(working_image, vec2<i32>(at), 0);
    let alpha = clamp(working.a, 0.0, 1.0);
    let output = rows_times(encode.working_to_output, unpremultiplied(working));
    let encoded = vec3<f32>(transferred(output.r), transferred(output.g), transferred(output.b));
    if (encode.channels == CHANNELS_FLOATS) {
        return vec4<f32>(encoded * alpha, alpha);
    }
    let offset = ORDERED_DITHER[at.y % ORDERED_DITHER_SIDE][at.x % ORDERED_DITHER_SIDE] / encode.code_steps.x;
    let dithered = clamp(encoded + offset, vec3<f32>(0.0), vec3<f32>(1.0)) * alpha;
    let color_steps = encode.code_steps.x;
    return vec4<f32>(
        nearest_code(dithered.r, color_steps),
        nearest_code(dithered.g, color_steps),
        nearest_code(dithered.b, color_steps),
        nearest_code(alpha, encode.code_steps.y),
    );
}
