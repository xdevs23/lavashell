// SPDX-License-Identifier: GPL-3.0-only

struct DecodeConstants {
    clear: vec4<f32>,
    output_to_working: array<vec3<f32>, 3>,
    transfer: u32,
};

@group(0) @binding(0) var output_image: texture_2d<f32>;

var<push_constant> decode: DecodeConstants;

// https://www.w3.org/TR/css-color-4/#color-conversion-code
fn srgb_to_linear(encoded: f32) -> f32 {
    if (encoded <= 0.04045) {
        return encoded / 12.92;
    }
    return pow((encoded + 0.055) / 1.055, 2.4);
}

// https://www.itu.int/rec/R-REC-BT.2100
fn pq_to_linear(encoded: f32) -> f32 {
    let powered = pow(clamp(encoded, 0.0, 1.0), 1.0 / PQ_M2);
    let luminance = pow(max(powered - PQ_C1, 0.0) / (PQ_C2 - PQ_C3 * powered), 1.0 / PQ_M1);
    return luminance * PQ_PEAK_IN_WORKING_UNITS;
}

fn untransferred(encoded: f32) -> f32 {
    switch decode.transfer {
        case TRANSFER_SRGB: {
            return srgb_to_linear(encoded);
        }
        case TRANSFER_PQ: {
            return pq_to_linear(encoded);
        }
        case TRANSFER_SC_RGB: {
            return encoded / SCRGB_WORKING_SCALE;
        }
        default: {
            return encoded;
        }
    }
}

@fragment
fn fs_decode(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let output = textureLoad(output_image, vec2<i32>(floor(position.xy)), 0);
    let alpha = clamp(output.a, 0.0, 1.0);
    let encoded = unpremultiplied(output);
    let linear = vec3<f32>(untransferred(encoded.r), untransferred(encoded.g), untransferred(encoded.b));
    let host = vec4<f32>(rows_times(decode.output_to_working, linear) * alpha, alpha);
    return decode.clear + host * (1.0 - decode.clear.a);
}
