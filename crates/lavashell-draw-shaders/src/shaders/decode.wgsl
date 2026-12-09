// SPDX-License-Identifier: GPL-3.0-only

struct DecodeConstants {
    clear: vec4<f32>,
    output_to_working: array<vec3<f32>, 3>,
    transfer: u32,
};

var<push_constant> decode: DecodeConstants;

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

@fragment
fn fs_fill() -> @location(0) vec4<f32> {
    return decode.clear;
}
